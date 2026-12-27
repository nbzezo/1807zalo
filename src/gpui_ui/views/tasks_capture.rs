//! Ctrl+J: one line that becomes a task, from anywhere in the app; and the picker that puts a task
//! into the message box of a conversation.

use gpui::{
    div, AnyElement, App, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::tasks_fields::TaskField;
use super::tasks_list::quick_preview;
use super::tasks_page::caption;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::inbox::is_hidden;
use crate::app_core::model::task_quick::{Capture, QuickRead};
use crate::chat::Thread;
use crate::gpui_ui::components::button::{Button, TextButton};
use crate::gpui_ui::components::check_box::check_box;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::paint::{close_cross, spinner, SPINNER};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, view_size, window_shadow};
use crate::personal_tasks::{RelatedKind, RelatedParty};
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::preview;
use crate::ui_core::type_scale::TextRole;

const WIDTH: f32 = 520.0;
/// Distance from the top of the window.
const TOP: f32 = 80.0;
/// Conversations listed in the picker.
const SEND_ROWS: usize = 40;
const SEND_WIDTH: f32 = 420.0;

impl Workspace {
    /// Open the box. The conversation on screen is offered as what the task is about, unless it is
    /// hidden. Returns whether tasks can be added now.
    pub fn start_capture(&mut self, cx: &mut Context<Self>) -> bool {
        if self.stored_only || self.switching || !self.loaded {
            return false;
        }
        let in_chat = !matches!(self.page(), Page::Tasks | Page::Notes);
        let settings = self.settings.read(cx);
        let thread = self
            .data
            .selected()
            .filter(|thread| in_chat && !is_hidden(settings, &thread.id, thread.presentation.hidden))
            .map(|thread| RelatedParty {
                kind: if thread.is_group { RelatedKind::Group } else { RelatedKind::Person },
                id: thread.id.clone(),
                display_name: thread.name.clone(),
            });
        self.tasks.data.open_capture(thread);
        cx.notify();
        true
    }

    pub fn end_capture(&mut self, cx: &mut Context<Self>) {
        self.tasks.data.quick.capture = None;
        cx.notify();
    }

    /// The app is being locked: keep the line for when the box opens again.
    pub fn put_capture_aside(&mut self, cx: &mut Context<Self>) {
        self.tasks.data.quick.put_capture_aside();
        cx.notify();
    }

    /// The Ctrl+J box as it is now.
    pub fn capture(&self) -> Option<&Capture> {
        self.tasks.data.quick.capture.as_ref()
    }

    fn change_capture(&mut self, change: impl FnOnce(&mut Capture), cx: &mut Context<Self>) {
        if let Some(capture) = &mut self.tasks.data.quick.capture {
            change(capture);
        }
        cx.notify();
    }

    /// Store the line; `keep` leaves the box open for the next one.
    fn submit_capture(&mut self, keep: bool, cx: &mut Context<Self>) {
        if self.tasks.data.quick.capture_pending.is_some() {
            return;
        }
        let Some(line) = self.capture().map(Capture::line).filter(|line| !line.text.is_empty()) else { return };
        match self.save_quick_task(&line, cx) {
            Ok(()) => {
                self.tasks.data.quick.capture_pending = Some(keep);
                self.change_capture(|capture| capture.error.clear(), cx);
            }
            Err(error) => self.change_capture(|capture| capture.error = error, cx),
        }
    }

    /// "Gửi vào hội thoại": the message, which can be changed, and the conversations. Choosing one
    /// opens it with the message in its box; the user sends it.
    pub(super) fn render_send_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pick = self.tasks.data.view.send.as_ref()?;
        let ready = !pick.text.trim().is_empty();
        let query = crate::vn_search::NameQuery::new(&pick.query);
        let locked = self.locked_threads(cx);
        let shown = |thread: &&Thread| !locked.contains(&thread.id) && query.matches(&thread.name);
        let found = self.data.threads.iter().filter(shown).take(SEND_ROWS);
        let rows = found.enumerate().map(|(at, thread)| {
            let glyph = if thread.is_group { lucide::USERS } else { lucide::USER };
            let id = thread.id.clone();
            let row = MenuItem::new(("send-row", at), thread.name.clone()).icon(glyph).enabled(ready);
            row.on_click(cx.listener(move |view, _, _, cx| view.fill_in(&id, cx))).into_any_element()
        });
        let mut rows: Vec<AnyElement> = rows.collect();
        if rows.is_empty() {
            rows.push(caption("Không có hội thoại phù hợp.", cx).into_any_element());
        }
        let is_new = !self.tasks.fields.has(TaskField::SendText);
        let text = self.task_area(TaskField::SendText, "", "Nội dung tin", (6, 12), window, cx);
        let search = self.task_box(TaskField::SendQuery, "Tìm hội thoại", "Tìm hội thoại", window, cx);
        if is_new {
            self.focus_task_field(TaskField::SendQuery, window, cx);
        }
        let about = "Tin được điền sẵn vào ô soạn tin. Bạn xem lại rồi tự bấm gửi.";
        let about = div().role_text(TextRole::Label).text_color(palette(cx).text_secondary).child(about);
        let list =
            div().id("send-rows").flex().flex_col().gap(pt(6.0)).max_h(pt(260.0)).overflow_y_scroll().children(rows);
        let cancel = Button::secondary("send-cancel", "Hủy").on_click(cx.listener(|view, _, _, cx| view.end_send(cx)));
        let content = div()
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .child(about)
            .child(text)
            .child(search)
            .child(list)
            .child(div().flex().child(cancel));
        let close = cx.listener(|view, _: &gpui::ClickEvent, _, cx| view.end_send(cx));
        let window = FloatingWindow::new("send-task", "Gửi vào hội thoại", content, close).as_wide_as(SEND_WIDTH);
        Some(window.without_cross().into_any_element())
    }

    pub(super) fn end_send(&mut self, cx: &mut Context<Self>) {
        self.tasks.data.view.send = None;
        self.tasks.fields.forget(TaskField::SendText);
        self.tasks.fields.forget(TaskField::SendQuery);
        cx.notify();
    }

    /// Put the message into the box of conversation `id` and open it.
    fn fill_in(&mut self, id: &str, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        let Some(text) = self.tasks.data.view.send.as_ref().map(|pick| pick.text.trim().to_owned()) else { return };
        if !self.may_leave_task(false, cx) {
            return;
        }
        self.end_send(cx);
        if !self.open_by_id(id, cx) {
            return;
        }
        let name = self.thread(id).map(|thread| thread.name.clone()).unwrap_or_default();
        self.append_to_box(&text, cx);
        let told = format!("Đã điền tin vào ô soạn của “{name}”. Hãy xem lại rồi bấm gửi.");
        cx.emit(WorkspaceEvent::Told(told));
    }
}

impl Workspace {
    /// Add `text` to what is written in the box of the open conversation.
    fn append_to_box(&mut self, text: &str, cx: &mut Context<Self>) {
        let written = &mut self.compose.model.input_message;
        if written.trim().is_empty() {
            text.clone_into(written);
        } else {
            written.push('\n');
            written.push_str(text);
        }
        cx.notify();
    }
}

/// The box was closed: by its cross, or because its task is stored.
pub struct CaptureClosed;

/// The Ctrl+J box.
pub struct TaskCapture {
    workspace: Entity<Workspace>,
    field: Entity<InputState>,
    /// The line as the field shows it.
    shown: String,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<CaptureClosed> for TaskCapture {}

impl TaskCapture {
    /// Takes the focus.
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx
            .new(|cx| InputState::new(window, cx).placeholder("vd: Gửi báo giá cho anh Nam chiều mai 3h #khách !cao"));
        let typed = cx.subscribe(&field, |view: &mut Self, field, event, cx| match event {
            InputEvent::Change => {
                view.shown = field.read(cx).value().to_string();
                let text = view.shown.clone();
                view.workspace.update(cx, |page, cx| page.change_capture(|capture| capture.text = text, cx));
            }
            InputEvent::PressEnter { shift, .. } => view.submit(*shift, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        let followed = cx.observe_in(&workspace, window, |view, _, window, cx| view.follow(window, cx));
        let mut view = Self { workspace, field, shown: String::new(), _subscriptions: [typed, followed] };
        view.follow(window, cx);
        view
    }

    /// Where the line is typed.
    pub fn field(&self) -> &Entity<InputState> {
        &self.field
    }

    fn submit(&mut self, keep: bool, cx: &mut Context<Self>) {
        self.shown = self.field.read(cx).value().to_string();
        let text = self.shown.clone();
        self.workspace.update(cx, |page, cx| page.change_capture(|capture| capture.text = text, cx));
        self.workspace.update(cx, |page, cx| page.submit_capture(keep, cx));
    }

    /// Show what the box holds now, or close with it.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut wants_focus = false;
        let text = self.workspace.update(cx, |page, _| {
            let capture = page.tasks.data.quick.capture.as_mut()?;
            wants_focus = std::mem::take(&mut capture.refocus);
            Some(capture.text.clone())
        });
        let Some(text) = text else { return cx.emit(CaptureClosed) };
        self.field.update(cx, |field, cx| {
            if self.shown != text {
                field.set_value(text.clone(), window, cx);
            }
            if wants_focus {
                field.focus(window, cx);
            }
        });
        self.shown = text;
        cx.notify();
    }
}

impl Render for TaskCapture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let page = self.workspace.read(cx);
        let Some(capture) = page.capture().cloned() else { return div() };
        let busy = page.tasks.data.quick.capture_pending.is_some();
        let catalog = page.label_catalog().to_vec();
        let now = chrono::Local::now().naive_local();
        let text = capture.text.trim().to_owned();
        let read = QuickRead::of(&text, None, now, &catalog, !capture.when_off);
        let change = |change: fn(&mut Capture)| -> ClickHandler {
            let workspace = self.workspace.clone();
            std::rc::Rc::new(move |_, _: &mut Window, cx: &mut App| {
                workspace.update(cx, |page, cx| page.change_capture(change, cx));
            })
        };
        let switch = change(|capture| capture.when_off = !capture.when_off);
        let preview_row = quick_preview(&read, capture.when_off, now, &catalog, switch, window, cx);
        let link = capture.thread.as_ref().map(|thread| {
            let name = format!("Gắn với hội thoại “{}”", preview(&thread.display_name, 40));
            let turn = change(|capture| capture.link = !capture.link);
            check_box("capture-link", name, capture.link, None, turn, window, cx).text_color(pal.text_primary)
        });
        let error = (!capture.error.is_empty())
            .then(|| div().role_text(TextRole::Label).text_color(pal.danger_text).child(capture.error.clone()));
        let ready = !busy && !text.is_empty();
        let add = Button::primary("capture-add", "Thêm").enabled(ready);
        let add = add.on_click(cx.listener(|view, _, _, cx| view.submit(false, cx)));
        let more = TextButton::new("capture-more", None, "Thêm và tiếp tục").enabled(ready);
        let more = more.on_click(cx.listener(|view, _, _, cx| view.submit(true, cx)));
        let turning = busy.then(|| spinner("capture-busy", SPINNER, pal.text_secondary));
        let foot = div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .child(add)
            .child(more)
            .children(turning)
            .child(div().flex_1())
            .child(caption("Esc để đóng", cx));
        let close = cx.listener(|view, _: &gpui::ClickEvent, _, cx| {
            view.workspace.update(cx, |page, cx| page.end_capture(cx));
        });
        let cross = Press::new("capture-close", "Đóng").on_click(Some(std::rc::Rc::new(close))).render(window, cx);
        let cross = cross.justify_center().size(pt(21.0)).text_color(pal.text_primary).child(close_cross());
        let title = div().flex_1().text_center().role_text(TextRole::Heading).child("Thêm công việc nhanh");
        let head = div()
            .flex()
            .items_center()
            .px(pt(14.0))
            .h(pt(50.0))
            .bg(pal.bg_hover)
            .rounded_t(pt(11.0))
            .border_b(pt(1.0))
            .border_color(pal.border)
            .child(title)
            .child(cross);
        let width = WIDTH.min(view_size(window).0 - 32.0);
        let body = div()
            .flex()
            .flex_col()
            .p(pt(14.0))
            .gap(pt(8.0))
            .child(TextField::new(&self.field, "Công việc mới").height(27.0).tight())
            .child(preview_row)
            .children(link)
            .children(error)
            .child(foot);
        let card = div()
            .id("task-capture")
            .w(pt(width))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(window_shadow(&pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .child(head)
            .child(body);
        div().absolute().inset_0().flex().justify_center().items_start().pt(pt(TOP)).child(card)
    }
}
