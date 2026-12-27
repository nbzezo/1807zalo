//! "Công việc": what the page keeps beside its model, the jobs it hands to the worker, and the
//! frame around the four layouts.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, deferred, div, AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, RenderImage, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window,
};

use super::file_chooser::FileChooserView;
use super::note_blocks::NoteBlocks;
use super::notes_editor::PaneLayer;
use super::tasks_detail::DateSlot;
use super::tasks_fields::{TaskField, TaskFields};
use super::tasks_list::RowMenu;
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::account_manager::{account_epoch, active_uin};
use crate::app_core::events::GuiEvent;
use crate::app_core::model::task_view::PageView;
use crate::app_core::model::tasks::{DeleteAsk, Effect, FollowAsk, FollowChoice, Leave, PaneInput, Tasks, BUSY};
use crate::app_core::worker::{send_command, WorkerCmd};
use crate::gpui_ui::components::button::{Button, IconButton};
use crate::gpui_ui::components::context_menu::MenuState;
use crate::gpui_ui::components::detail_pane::PaneMemory;
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::drop_card::DropCard;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::notice::{Notice, Tone};
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::popup::{Close, DIALOG_PRIORITY};
use crate::gpui_ui::components::press::{usable, ClickHandler, Press};
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{hovered_fill, palette, pt, sheet, solid, through, view_size};
use crate::note_image_work::ImageWork;
use crate::personal_tasks::{PersonalTask, TaskKind, TaskState};
use crate::task_editor::{TaskEditor, TaskRecovery};
use crate::task_work::{TaskJob, TaskPatch, TaskRequest};
use crate::ui_core::control_metrics::{BUTTON_PAD_X, CONTROL_HEIGHT};
use crate::ui_core::detail_pane::{is_sheet, PanePlace, PaneState, DOCK_WIDTH};
use crate::ui_core::hover_bar::Area;
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::title_bar;
use crate::ui_core::type_scale::TextRole;

/// Narrowest page that keeps the left column; below it the entries become chips above the list.
const NAV_MIN_PAGE: f32 = 860.0;
/// Below this width the header puts its controls on a second row.
const HEADER_ONE_ROW: f32 = 640.0;
/// Room around the main column.
const PAD: (f32, f32) = (20.0, 16.0);
pub(super) const SIGNED_OUT: &str = "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại để lưu công việc.";
/// How often what depends on the clock is looked at again.
const CLOCK: Duration = Duration::from_secs(30);

pub(super) struct TasksPage {
    pub data: Tasks,
    pub fields: TaskFields,
    /// The open popover.
    pub card: DropCard,
    /// Right-click menu of the page, and what it is for.
    pub menu: Entity<MenuState>,
    pub menu_for: Option<RowMenu>,
    /// How the user wants the detail pane.
    pub pane: Entity<PaneMemory>,
    /// The same over the other pages, where it floats until the user pins it.
    pub away: Entity<PaneMemory>,
    /// Has the focus over another page while no field of the pane does.
    pub away_focus: FocusHandle,
    /// The task on its way was asked for over another page, and opens there.
    pub opens_away: bool,
    /// Editor of the description, and the opening of the pane it belongs to.
    pub description: Option<(u64, Entity<NoteBlocks>, Subscription)>,
    /// Pictures of [`crate::app_core::model::task_files::TaskFiles::previews`].
    pub previews: HashMap<String, Arc<RenderImage>>,
    pub images: ImageWork,
    /// "Chọn tệp hội thoại" for the open task, and what tells of its answer.
    pub chooser: Option<(Entity<FileChooserView>, Subscription)>,
    /// It was asked for and opens with the next frame.
    pub chooser_wanted: bool,
    /// Date editor of the open popover.
    pub date: Option<DateSlot>,
    /// The popover of an appointment's time shows its end.
    pub time_end: bool,
    /// Name of a label being made for this opening of the pane.
    pub label_wanted: Option<(u64, String)>,
    /// Minutes before the deadline as typed.
    pub minutes: String,
    /// The reminder those minutes were taken from.
    pub minutes_of: Option<i64>,
    /// The labels changed: the tasks are read again.
    pub stale: bool,
    /// The contents of the pane are on screen.
    pub pane_shown: bool,
    pub list_scroll: ScrollHandle,
    pub board_scroll: ScrollHandle,
    pub column_scrolls: [ScrollHandle; 4],
    pub calendar_scroll: ScrollHandle,
    pub agenda_scroll: ScrollHandle,
    pub timeline_scroll: ScrollHandle,
    pub pane_scroll: ScrollHandle,
    /// Has the keys while a question is open.
    question: FocusHandle,
    /// What had them before; `Some` while a question is open.
    asked: Option<Option<FocusHandle>>,
    since: Instant,
    /// Looks again when the open task may save itself.
    wake: Option<Task<()>>,
    _clock: Task<()>,
    _redraw: [Subscription; 3],
}

impl TasksPage {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let menu = cx.new(|cx| MenuState::new(window, cx));
        let redraw = cx.observe(&menu, |_, _, cx| cx.notify());
        let pinned = PaneState { pinned: true, ..PaneState::default() };
        let pane = cx.new(|_| PaneMemory::new(pinned));
        let moved = cx.observe(&pane, |_, _, cx| cx.notify());
        let away = cx.new(|_| PaneMemory::default());
        let away_moved = cx.observe(&away, |_, _, cx| cx.notify());
        let clock = cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(CLOCK).await;
            if view.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });
        Self {
            data: Tasks::default(),
            fields: TaskFields::default(),
            card: DropCard::new(cx),
            menu,
            menu_for: None,
            pane,
            away,
            away_focus: cx.focus_handle(),
            opens_away: false,
            description: None,
            previews: HashMap::new(),
            images: ImageWork::default(),
            chooser: None,
            chooser_wanted: false,
            date: None,
            time_end: false,
            label_wanted: None,
            minutes: String::new(),
            minutes_of: None,
            stale: false,
            pane_shown: false,
            list_scroll: ScrollHandle::new(),
            board_scroll: ScrollHandle::new(),
            column_scrolls: std::array::from_fn(|_| ScrollHandle::new()),
            calendar_scroll: ScrollHandle::new(),
            agenda_scroll: ScrollHandle::new(),
            timeline_scroll: ScrollHandle::new(),
            pane_scroll: ScrollHandle::new(),
            question: cx.focus_handle(),
            asked: None,
            since: cx.background_executor().now(),
            wake: None,
            _clock: clock,
            _redraw: [redraw, moved, away_moved],
        }
    }
}

/// The wall clock in the model's unit.
pub(super) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// What follows the pointer while a task is dragged.
pub(super) struct Ghost(SharedString);

impl Ghost {
    pub fn of(title: &str) -> Self {
        Self(crate::ui_core::note_board::preview(title, 40).into())
    }
}

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let card = div()
            .p(pt(6.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(8.0))
            .shadow(crate::gpui_ui::theme::popup_shadow(&pal, window))
            .role_text(TextRole::Label)
            .text_color(pal.text_primary)
            .child(self.0.clone());
        div().flex().pl(pt(12.0)).pt(pt(8.0)).child(card)
    }
}

/// Small muted line.
pub(super) fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div().role_text(TextRole::Caption).text_color(palette(cx).text_muted).child(text.into())
}

/// Text the size of a label, in the secondary color.
pub(super) fn label_text(text: impl Into<SharedString>, cx: &App) -> Div {
    div().role_text(TextRole::Label).text_color(palette(cx).text_secondary).child(text.into())
}

/// A spinner and what is going on.
pub(super) fn busy_line(id: &'static str, text: &'static str, cx: &App) -> Div {
    let ink = palette(cx).text_secondary;
    let turning = spinner(id, SPINNER, ink);
    div().flex().flex_none().items_center().gap(pt(8.0)).child(turning).child(label_text(text, cx))
}

/// `content` in an area that scrolls down, with its bar.
pub(super) fn scrolled(id: &'static str, handle: &ScrollHandle, content: Div, window: &Window, cx: &App) -> Div {
    let area = div().id(id).size_full().overflow_y_scroll().track_scroll(handle).pr(pt(BAR_ROOM)).child(content);
    div().relative().flex_1().min_h_0().min_w_0().child(area).child(scrolling::bar(handle, window, cx))
}

/// The same for narrow contents, which leave room for the bar only while there is more to see.
pub(super) fn scrolled_when_long(
    id: &'static str,
    handle: &ScrollHandle,
    content: Div,
    window: &Window,
    cx: &Context<Workspace>,
) -> Div {
    let is_long = |handle: &ScrollHandle| handle.max_offset().y > gpui::Pixels::ZERO;
    let long = is_long(handle);
    let (measured, view) = (handle.clone(), cx.weak_entity());
    let check = canvas(
        move |_, _, cx| {
            if is_long(&measured) != long {
                cx.defer(move |cx| {
                    let _ = view.update(cx, |_, cx| cx.notify());
                });
            }
        },
        |_, (), _, _| (),
    );
    let room = if long { BAR_ROOM } else { 0.0 };
    let area = div().id(id).size_full().overflow_y_scroll().track_scroll(handle).pr(pt(room)).child(content);
    let bar = long.then(|| scrolling::bar(handle, window, cx));
    div().relative().flex_1().min_h_0().min_w_0().child(area).child(check.absolute().size_0()).children(bar)
}

impl Workspace {
    /// Whether tasks can be read and written now.
    pub(super) fn tasks_ready(&self) -> bool {
        self.loaded && !self.stored_only && !self.switching && !self.wiping
    }

    pub fn tasks(&self) -> &Tasks {
        &self.tasks.data
    }

    fn task_request_current(&self, request: &TaskRequest) -> bool {
        let epoch = account_epoch();
        self.tasks.data.work.accepts(request, &self.account.uin, epoch, !self.stored_only, self.switching)
            && request.account == active_uin()
            && request.epoch == epoch
    }

    pub(super) fn send_task_job(&mut self, job: TaskJob, cx: &mut Context<Self>) {
        if !self.tasks_ready() {
            return;
        }
        let Some(request) = self.tasks.data.begin(&self.account.uin, account_epoch()) else { return };
        if Tasks::moves_reminders(&job) {
            self.notes.data.reminders.invalidate();
        }
        let sent = send_command(WorkerCmd::PersonalTask { request, job: job.clone() });
        self.tasks.data.started(job, sent);
        cx.notify();
    }

    /// Send `job`, or say that another one is running.
    pub(super) fn send_task_job_or_say_busy(&mut self, job: TaskJob, cx: &mut Context<Self>) {
        if self.tasks.data.loading {
            cx.emit(WorkspaceEvent::Told(BUSY.to_owned()));
        } else {
            self.send_task_job(job, cx);
        }
    }

    /// Send a change of a row, unless it is about the open task or first asks about related ones.
    pub(super) fn change_task(&mut self, job: Option<TaskJob>, cx: &mut Context<Self>) {
        let Some(job) = job else { return };
        let (job, told) = self.tasks.data.spare_open_task(job);
        if let Some(told) = told {
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
        }
        if let Some(job) = job.and_then(|job| self.tasks.data.ask_follow_ups(job)) {
            self.send_task_job(job, cx);
        }
        cx.notify();
    }

    pub(super) fn patch_tasks(&mut self, targets: Vec<(i64, i64)>, patch: TaskPatch, cx: &mut Context<Self>) {
        self.change_task(Some(TaskJob::Patch { targets, patch }), cx);
    }

    /// Keep the tasks up to date while this screen is drawn: read what is missing, clean up copies
    /// and save an open task that changed.
    pub(super) fn follow_tasks(&mut self, cx: &mut Context<Self>) {
        if !self.tasks_ready() {
            self.tasks.data.stop();
            return;
        }
        let (uin, epoch) = (self.account.uin.clone(), account_epoch());
        if uin.is_empty() {
            return;
        }
        if self.tasks.data.is_foreign(&uin, epoch) {
            self.drop_task_pictures();
            self.tasks.data.leave_account();
            self.tasks.data.enter_account(&uin, epoch);
        }
        if self.tasks.data.detail.editor.is_none() {
            if let Some(editor) = self.tasks.data.recovered(&uin, self.page() == Page::Tasks) {
                self.install_task_editor(editor, cx);
            }
        }
        if self.tasks.data.detail.editor.is_some() {
            let menu_open = self.tasks.card.is_open();
            self.settle_task_pane(PaneInput { menu_open, ..PaneInput::default() }, cx);
        }
        if self.tasks.stale && !self.tasks.data.loading {
            self.tasks.stale = false;
            self.tasks.data.invalidate();
        }
        if self.tasks.data.cleans_up(&uin) {
            self.clean_task_files(cx);
        } else if let Some(job) = self.tasks.data.wanted_read() {
            self.send_task_job(job, cx);
        }
    }

    /// Something the worker did for tasks.
    pub fn tasks_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        match event {
            GuiEvent::PersonalTask { request, result } if self.task_request_current(&request) => {
                let labels = self.labels.as_ref().map(|labels| labels.catalog.as_slice());
                let on_page = std::mem::take(&mut self.tasks.opens_away) || self.page() == Page::Tasks;
                let effects = self.tasks.data.came(&request.account, result, on_page, labels);
                for effect in effects {
                    match effect {
                        Effect::Toast(text) => cx.emit(WorkspaceEvent::Told(text)),
                        Effect::Created { text, account, id, revision } => {
                            cx.emit(WorkspaceEvent::TaskMade { text, account, id, revision });
                        }
                        Effect::Open(editor) => self.show_task_editor(*editor, cx),
                        Effect::ClosePane => self.drop_task_pictures(),
                        Effect::Send(job) => self.send_task_job(job, cx),
                    }
                }
                self.tasks.data.return_focus = false;
            }
            event @ (GuiEvent::NotePreviewsLoaded { task: true, .. }
            | GuiEvent::NoteImageLoaded { task: true, .. }
            | GuiEvent::NoteFileResolved { task: true, .. }
            | GuiEvent::NoteAttachmentsPicked { task: true, .. }) => self.task_files_came(event, cx),
            _ => return,
        }
        cx.notify();
    }

    /// "Hoàn tác" of a task that was just made.
    pub fn undo_task_create(&mut self, account: &str, id: i64, revision: i64, cx: &mut Context<Self>) {
        if account != self.account.uin {
            return;
        }
        if self.tasks.data.detail.open_id() == Some(id) {
            let told = "Công việc đang mở trong ngăn chi tiết. Đóng ngăn rồi xóa nếu cần.";
            return cx.emit(WorkspaceEvent::Told(told.to_owned()));
        }
        self.send_task_job(TaskJob::Delete { id, revision }, cx);
    }

    /// Show `editor` in the detail pane, on the page of tasks.
    pub(super) fn install_task_editor(&mut self, editor: TaskEditor, cx: &mut Context<Self>) {
        self.show_tasks_page(cx);
        self.show_task_editor(editor, cx);
    }

    /// Show `editor` in the detail pane, over whatever page is on screen.
    pub(super) fn show_task_editor(&mut self, editor: TaskEditor, cx: &mut Context<Self>) {
        self.tasks.data.files.clear_images();
        self.drop_task_pictures();
        self.tasks.data.files.error.clear();
        self.tasks.data.open_editor(editor);
        self.tasks.card.forget();
        self.tasks.date = None;
        for pane in [&self.tasks.pane, &self.tasks.away] {
            pane.update(cx, |pane, _| pane.state.minimized = false);
        }
        self.task_in_front = true;
        self.tasks.pane_shown = true;
        self.tasks.minutes_of = None;
        self.tasks.pane_scroll = ScrollHandle::new();
        if self.shows_note() && self.page() == Page::Tasks {
            self.once_note_is_stored(Box::new(Self::shrink_note), cx);
        }
        cx.notify();
    }

    pub(super) fn is_choosing_task_file(&self) -> bool {
        self.tasks.chooser.is_some()
    }

    /// Show the task a reminder was about. Returns whether the one open before allowed it.
    pub fn open_reminded_task(&mut self, task: PersonalTask, cx: &mut Context<Self>) -> bool {
        if task.id.is_some() && self.tasks.data.detail.open_id() == task.id {
            self.show_tasks_page(cx);
            return true;
        }
        let free = self.may_leave_task(false, cx);
        if free {
            self.install_task_editor(TaskEditor::new(task), cx);
        }
        free
    }

    /// An empty task of `kind`, in the open list.
    pub(super) fn new_task(&mut self, kind: TaskKind, cx: &mut Context<Self>) {
        if !self.tasks_ready() || !self.may_leave_task(false, cx) {
            return;
        }
        match PersonalTask::new(&self.account.uin, kind) {
            Ok(mut task) => {
                task.content.list_id = self.tasks.data.view.scope;
                self.show_task_editor(TaskEditor::new(task), cx);
            }
            Err(error) => self.tasks.data.error = error.to_string(),
        }
        cx.notify();
    }

    /// Open task `id` from a row.
    pub(super) fn open_task(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.tasks.data.loading {
            return;
        }
        if self.tasks.data.detail.editor.is_none() || self.may_leave_task(false, cx) {
            self.send_task_job(TaskJob::Open { id }, cx);
        }
    }

    /// Open an unsaved copy.
    pub(super) fn open_task_copy(&mut self, copy: PersonalTask, cx: &mut Context<Self>) {
        self.show_task_editor(TaskEditor::new(copy), cx);
        cx.emit(WorkspaceEvent::Told("Đã tạo bản sao. Bấm Lưu để giữ.".to_owned()));
    }

    /// Whether the open task can be left, which closes it. Otherwise the user is told or asked why.
    pub fn may_leave_task(&mut self, exiting: bool, cx: &mut Context<Self>) -> bool {
        self.take_marked_tasks(cx);
        let uin = self.account.uin.clone();
        cx.notify();
        match self.tasks.data.may_leave(&uin, exiting, None) {
            Leave::Free => true,
            Leave::PaneClosed => {
                self.drop_task_pictures();
                true
            }
            Leave::Stay(reason) => {
                cx.emit(WorkspaceEvent::Told(reason.to_owned()));
                false
            }
            Leave::Asks => {
                self.show_tasks_page(cx);
                false
            }
        }
    }

    /// The app is being locked, or this screen closes.
    pub(super) fn pause_tasks(&mut self, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        self.tasks.data.stop();
        self.tasks.data.files.clear_images();
        self.drop_task_pictures();
        self.close_task_menus(cx);
        self.tasks.data.quick.capture = None;
        self.tasks.asked = None;
    }

    pub(super) fn close_task_menus(&mut self, cx: &mut Context<Self>) {
        self.tasks.menu.update(cx, |menu, cx| menu.forget(cx));
        self.tasks.menu_for = None;
        self.tasks.card.forget();
        self.tasks.date = None;
        self.tasks.data.view.timeline_drag = None;
    }

    /// Unsaved tasks of every account, for the screen after this one.
    pub fn take_task_recovery(&mut self, cx: &mut Context<Self>) -> TaskRecovery {
        self.take_marked_tasks(cx);
        self.tasks.data.leave_account();
        std::mem::take(&mut self.tasks.data.detail.recovery)
    }

    pub fn keep_task_recovery(&mut self, recovery: TaskRecovery) {
        self.tasks.data.detail.recovery = recovery;
    }

    /// The page is no longer drawn.
    pub(super) fn leave_tasks(&mut self, cx: &mut Context<Self>) {
        self.close_task_menus(cx);
        self.tasks.asked = None;
    }

    pub(super) fn overdue_tasks(&self) -> String {
        self.tasks.data.overdue_badge(now_ms())
    }

    /// Keep the pane in step after the user worked in it.
    pub(super) fn settle_task_pane(&mut self, input: PaneInput, cx: &mut Context<Self>) {
        let now = cx.background_executor().now().duration_since(self.tasks.since).as_secs_f64();
        let Some(editor) = self.tasks.data.detail.editor.take() else { return };
        let uin = self.account.uin.clone();
        let step = self.tasks.data.settle_pane(&uin, editor, input, now);
        self.tasks.wake = step.wait.map(|wait| {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs_f64(wait + 0.02)).await;
                let _ = view.update(cx, |_, cx| cx.notify());
            })
        });
        if step.closed {
            self.drop_task_pictures();
        }
        if let Some(job) = step.job {
            if self.tasks_ready() {
                self.send_task_job(job, cx);
            } else {
                if let Some(editor) = self.tasks.data.detail.editor.as_mut() {
                    editor.cancel_save();
                }
                cx.emit(WorkspaceEvent::Told(SIGNED_OUT.to_owned()));
            }
        }
    }

    /// The user asked for something in the pane.
    pub(super) fn use_task_pane(&mut self, input: PaneInput, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        self.settle_task_pane(input, cx);
        cx.notify();
    }
}

impl Workspace {
    /// Whether a dialog about tasks is open above the page.
    pub fn asks_about_tasks(&self) -> bool {
        let data = &self.tasks.data;
        data.detail.confirm_discard
            || data.follow_ask.is_some()
            || data.confirm_delete.is_some()
            || data.view.delete_list.is_some()
            || data.view.send.is_some()
            || self.tasks.chooser.is_some()
    }

    /// Whether the open task has the keys of its pane: always on its page, and over another one while
    /// the cursor is in it.
    pub fn task_has_keys(&self, window: &Window, cx: &App) -> bool {
        let inside = || self.tasks.away_focus.contains_focused(window, cx);
        self.tasks.data.detail.editor.is_some() && (self.page() == Page::Tasks || inside())
    }

    /// Whether a popover of the page is open.
    pub fn has_task_card(&self) -> bool {
        self.tasks.card.is_open()
    }

    /// Whether a dialog or menu of the page has the keys.
    fn tasks_ask(&self, cx: &App) -> bool {
        self.asks_about_tasks() || self.tasks.card.is_open() || self.tasks.menu.read(cx).is_open()
    }

    /// Whether "Công việc" is shown and takes keys.
    fn tasks_listen(&self, cx: &App) -> bool {
        self.page() == Page::Tasks && !self.tasks_ask(cx)
    }

    /// Ctrl+N. Returns whether the page took the key.
    pub fn new_task_key(&mut self, cx: &mut Context<Self>) -> bool {
        let takes = self.tasks_listen(cx);
        if takes && !self.tasks.data.loading {
            self.new_task(TaskKind::Work, cx);
        }
        takes
    }

    /// Ctrl+S.
    pub fn save_task_key(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let takes = self.task_has_keys(window, cx);
        if takes {
            self.use_task_pane(PaneInput { save: true, ..PaneInput::default() }, cx);
        }
        takes
    }

    /// Ctrl+D.
    pub fn copy_task_key(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.tasks.data.detail.open_id().is_some() && self.tasks.pane_shown;
        let takes = self.tasks_listen(cx) && open;
        if takes && !self.tasks.data.loading {
            self.duplicate_open_task(cx);
        }
        takes
    }

    /// A key while no field or button has the focus.
    pub fn task_key(&mut self, key: &str, with_control: bool, cx: &mut Context<Self>) -> bool {
        if !self.tasks_listen(cx)
            || self.tasks.data.view.page_view != PageView::List
            || self.tasks.data.quick.capture.is_some()
        {
            return false;
        }
        match key {
            "up" | "down" if !with_control => self.step_task(key == "up", cx),
            "enter" if with_control => self.complete_task_at_cursor(cx),
            "enter" => {
                if let Some(cursor) = self.tasks.data.view.cursor {
                    self.open_task(cursor.id, cx);
                }
            }
            "/" if !with_control => self.tasks.data.view.focus_search = true,
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Esc: closes what is nearest to the user. Returns whether something was.
    pub fn escape_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let on_page = self.page() == Page::Tasks;
        if !on_page && !self.asks_about_tasks() && !self.has_task_card() && !self.task_has_keys(window, cx) {
            return false;
        }
        cx.notify();
        if self.tasks.chooser.take().is_some() {
            return true;
        }
        if self.tasks.card.close(window, cx) {
            self.tasks.date = None;
            return true;
        }
        let typing = |field| self.is_task_field_focused(field, window, cx);
        if typing(TaskField::Quick) {
            self.tasks.data.quick.close();
        } else if typing(TaskField::ListName) {
            self.tasks.data.view.list_name = None;
        } else if typing(TaskField::SectionName) {
            self.tasks.data.view.section_name = None;
        } else if typing(TaskField::ViewName) {
            self.tasks.data.view.view_name = None;
        } else if self.tasks.data.view.send.is_some() {
            self.end_send(cx);
        } else if self.tasks.data.detail.editor.is_some() && self.tasks.pane_shown {
            self.use_task_pane(PaneInput { close: true, ..PaneInput::default() }, cx);
        } else if on_page && !self.tasks.data.view.picked.is_empty() {
            self.tasks.data.view.picked.clear();
        } else {
            return false;
        }
        true
    }

    /// Enter in a field.
    pub(super) fn task_entered(&mut self, field: TaskField, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        match field {
            TaskField::Quick => self.submit_quick_task(shift, cx),
            TaskField::ListName | TaskField::SectionName | TaskField::ViewName => self.submit_task_name(field, cx),
            TaskField::Location => self.close_task_card(window, cx),
            TaskField::Subtask => self.submit_subtask(cx),
            TaskField::Comment => self.submit_comment(cx),
            TaskField::Check(at) => {
                let detail = &mut self.tasks.data.detail;
                if let Some(mut editor) = detail.editor.take() {
                    detail.add_check(&mut editor.task.content.checklist, Some(at));
                    detail.editor = Some(editor);
                }
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Workspace {
    pub(super) fn close_task_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tasks.card.close(window, cx);
        self.tasks.date = None;
        cx.notify();
    }

    pub(super) fn task_card_closer(cx: &Context<Self>) -> Close {
        let view = cx.weak_entity();
        Rc::new(move |window, cx| {
            let _ = view.update(cx, |view, cx| view.close_task_card(window, cx));
        })
    }

    /// Handler that opens or closes the popover `key`.
    pub(super) fn task_card_toggle(key: impl Into<SharedString>, cx: &Context<Self>) -> ClickHandler {
        let key = key.into();
        Self::on_click(cx, move |view, window, cx| {
            view.tasks.date = None;
            view.tasks.card.toggle(key.clone(), window, cx);
            cx.notify();
        })
    }

    /// `trigger` with the popover `key` under it, whose rows are drawn only while it is open.
    pub(super) fn with_task_card(
        &mut self,
        key: &str,
        trigger: impl IntoElement,
        min_width: f32,
        rows: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.tasks.card.is(key) {
            return trigger.into_any_element();
        }
        let rows = rows(self, window, cx);
        let close = Self::task_card_closer(cx);
        self.tasks.card.attach(trigger, min_width, rows, close, window, cx).into_any_element()
    }

    /// Row of a popover that does `act` and closes it.
    pub(super) fn card_row(
        item: MenuItem,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        item.on_click(cx.listener(move |view, _, window, cx| {
            view.close_task_card(window, cx);
            act(view, cx);
            cx.notify();
        }))
        .into_any_element()
    }
}

impl Workspace {
    pub(super) fn render_tasks(
        &mut self,
        columns: Columns,
        note: &PaneLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let screen = view_size(window);
        let now = now_ms();
        let widths = self.settings.read(cx).task_column_widths_by_uin.get(&self.account.uin).cloned();
        self.tasks.data.view.use_widths(&self.account.uin, widths.as_ref());
        self.tasks.data.count_quick(now);
        let (right, bottom) = (screen.0 - columns.gap, columns.height - columns.gap);
        let page = Area { left: columns.nav_width, top: 0.0, right, bottom };
        let pane = self.render_task_pane(columns, (screen, page), note, window, cx);
        let docked = matches!(pane, Some((PanePlace::Column, _)));
        let room = page.width() - if docked { DOCK_WIDTH } else { 0.0 };
        let nav = self.tasks.data.view.nav_open && room >= NAV_MIN_PAGE;
        let nav_column = nav.then(|| self.render_tasks_nav(window, cx));
        let width = room - if nav { super::tasks_nav::NAV_WIDTH } else { 0.0 } - 2.0 * PAD.0;
        let header = self.tasks_header(width, window, cx);
        let notices = self.tasks_notices(cx);
        let toolbar = self.tasks_toolbar(width, window, cx);
        let content = match self.tasks.data.view.page_view {
            PageView::List => self.render_task_list(width, nav, now, window, cx),
            PageView::Board => self.render_task_board(width, now, window, cx),
            PageView::Calendar => self.render_task_calendar(width, now, window, cx),
            PageView::Timeline => self.render_task_timeline(width, now, window, cx),
        };
        let main = div()
            .flex()
            .flex_col()
            .size_full()
            .px(pt(PAD.0))
            .py(pt(PAD.1))
            .gap(pt(8.0))
            .bg(through(&pal, pal.bg_app))
            .child(header)
            .children(notices)
            .child(toolbar)
            .child(content);
        let picks = self.tasks.data.view.page_view != PageView::Calendar && !self.tasks.data.picked().is_empty();
        let bulk = picks.then(|| self.task_bulk_bar(window, cx));
        let menu = self.render_task_menu(window, cx);
        let (docked, over) = match pane {
            Some((PanePlace::Column, pane)) => (Some(pane), None),
            Some((_, pane)) => (None, Some(pane)),
            None => (None, None),
        };
        let enabled = self.tasks_enabled(window);
        let whole = |top: f32, height: f32| {
            div().absolute().left(pt(-columns.nav_width)).top(pt(top)).w(pt(screen.0)).h(pt(height))
        };
        let contents = div().flex().flex_1().min_w_0().h_full();
        let contents = contents.child(usable(main, enabled).flex_1().min_w_0()).children(docked);
        let covering = self.task_cover(window, cx);
        div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .children(nav_column.map(|column| usable(column, enabled).flex_none()))
            .child(sheet(contents, columns.gap, &pal, window))
            .children(menu)
            .children(over.map(|pane| whole(0.0, columns.height).child(pane)))
            .children(bulk.map(|bar| {
                let row = whole(0.0, columns.height).flex().items_end().justify_center().pb(pt(20.0));
                deferred(row.child(bar)).with_priority(1)
            }))
            .children(
                covering.map(|asks| {
                    deferred(whole(-title_bar::HEIGHT, screen.1).child(asks)).with_priority(DIALOG_PRIORITY)
                }),
            )
            .into_any_element()
    }

    /// The dialog about tasks that waits for an answer, once everything else of them is drawn.
    pub(super) fn task_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let question = self.task_question(window, cx);
        let send = self.render_send_picker(window, cx);
        self.follow_file_chooser(window, cx);
        let chooser = self.tasks.chooser.as_ref().map(|(chooser, _)| chooser.clone().into_any_element());
        self.focus_task_fields(window, cx);
        if self.tasks.card.close_unless_drawn(window, cx) {
            self.tasks.date = None;
        }
        question.or(chooser).or(send)
    }

    /// Put the cursor where the model wants it.
    fn focus_task_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_page = self.page() == Page::Tasks;
        let data = &mut self.tasks.data;
        let mut wanted = None;
        if std::mem::take(&mut data.view.focus_search) && on_page {
            wanted = Some(TaskField::Search);
        }
        if on_page && !data.loading && data.quick.slot.is_some() && std::mem::take(&mut data.quick.refocus) {
            wanted = Some(TaskField::Quick);
        }
        if data.detail.editor.is_some() && self.tasks.pane_shown {
            if !data.loading && std::mem::take(&mut data.quick.subtask_refocus) {
                wanted = Some(TaskField::Subtask);
            }
            if std::mem::take(&mut data.detail.focus_title) {
                wanted = Some(TaskField::Title);
            }
            if let Some(at) = data.detail.focus_check.take() {
                wanted = Some(TaskField::Check(at));
            }
        }
        if let Some(field) = wanted {
            self.focus_task_field(field, window, cx);
        }
    }

    /// Whether the list may be used: nothing covers it and no other account is being opened.
    pub(super) fn tasks_enabled(&self, window: &Window) -> bool {
        !self.switching && (self.tasks.data.detail.editor.is_none() || !is_sheet(view_size(window).0))
    }

    /// Show the tasks as a list, a board, a calendar or a timeline.
    pub fn show_task_layout(&mut self, layout: PageView, cx: &mut Context<Self>) {
        self.tasks.data.view.page_view = layout;
        self.tasks.data.view.cursor = None;
        cx.notify();
    }

    /// Title, count and what is going on, then the controls of the page.
    fn tasks_header(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let data = &self.tasks.data;
        let open_nav = (!data.view.nav_open).then(|| {
            IconButton::new("tasks-open-nav", lucide::LIST, "Mở cột Việc của tôi").on_click(cx.listener(
                |view, _, _, cx| {
                    view.tasks.data.view.nav_open = true;
                    cx.notify();
                },
            ))
        });
        let dot = data.open_list().map(|list| div().flex_none().size(pt(12.0)).rounded(pt(6.0)).bg(solid(list.color)));
        let title = div()
            .relative()
            .top(pt(-3.0))
            .role_text(TextRole::Heading)
            .strong()
            .text_color(pal.text_primary)
            .truncate();
        let summary = data.loaded.then(|| {
            let text = data.view_summary(now_ms());
            div().flex_none().relative().top(pt(-2.0)).role_text(TextRole::Label).text_color(pal.text_muted).child(text)
        });
        let busy = data.loading.then(|| busy_line("tasks-busy", "Đang xử lý công việc…", cx));
        let about = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(pt(8.0))
            .min_h(pt(if width >= HEADER_ONE_ROW { CONTROL_HEIGHT } else { 23.0 }))
            .children(open_nav)
            .children(dot)
            .child(title.child(written(data.heading())))
            .children(summary)
            .children(busy);
        let mut controls = self.tasks_header_controls(window, cx);
        if width >= HEADER_ONE_ROW {
            controls.reverse();
            let controls = div().flex().flex_none().items_center().gap(pt(8.0)).children(controls);
            div().flex().flex_none().items_center().gap(pt(8.0)).child(about).child(controls)
        } else {
            let controls = div().flex().flex_wrap().items_center().gap(pt(8.0)).children(controls);
            div().flex().flex_col().flex_none().gap(pt(8.0)).child(about).child(controls)
        }
    }

    /// "Tạo ▾", "Gửi tóm tắt" and the switch of layouts, from the most important one on.
    fn tasks_header_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let send = IconButton::new(
            "tasks-send",
            lucide::SEND,
            "Gửi tóm tắt vào hội thoại · điền sẵn vào ô soạn tin, không tự gửi",
        );
        let send = send.enabled(self.tasks.data.loaded).on_click(cx.listener(|view, _, _, cx| {
            let text = view.tasks.data.summary_message(now_ms());
            view.send_task_text(text, cx);
        }));
        let layouts = Segmented::new("tasks-layout", self.tasks.data.view.page_view, PageView::ALL, {
            let view = cx.weak_entity();
            move |layout, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.show_task_layout(layout, cx));
            }
        });
        vec![self.create_button(window, cx), send.into_any_element(), layouts.into_any_element()]
    }

    /// "Tạo": the text makes a task, the arrow offers more.
    fn create_button(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        const KEY: &str = "tasks-create";
        let pal = palette(cx);
        let enabled = !self.tasks.data.loading;
        let hover = hovered_fill(&pal, pal.primary);
        let half = |id: &'static str, name: &'static str, hint: &'static str| {
            Press::new(id, name).enabled(enabled).fade_disabled().tooltip(Some(hint.into())).radius(8.0)
        };
        let create = Self::on_click(cx, |view, _, cx| view.new_task(TaskKind::Work, cx));
        let fill = if enabled { pal.primary } else { pal.primary.opacity(0.45) };
        let text = half("tasks-create-main", "Tạo", "Tạo công việc (Ctrl+N)")
            .on_click(Some(create))
            .render(window, cx)
            .h(pt(CONTROL_HEIGHT))
            .px(pt(BUTTON_PAD_X))
            .rounded_r(pt(0.0))
            .bg(fill)
            .when(enabled, |el| el.hover(|style| style.bg(hover)))
            .role_text(TextRole::Body)
            .strong()
            .text_color(pal.primary_fg)
            .child("Tạo");
        let toggle: ClickHandler = Self::task_card_toggle(KEY, cx);
        let line = div().absolute().left_0().top(pt(7.0)).bottom(pt(7.0)).w(pt(1.0));
        let arrow = half("tasks-create-more", "Chọn loại để tạo", "Chọn loại để tạo")
            .expanded(self.tasks.card.is(KEY))
            .on_click(Some(toggle))
            .render(window, cx)
            .justify_center()
            .w(pt(26.0))
            .h(pt(CONTROL_HEIGHT))
            .rounded_l(pt(0.0))
            .bg(fill)
            .when(enabled, |el| el.hover(|style| style.bg(hover)))
            .text_color(pal.primary_fg)
            .child(line.bg(pal.primary_fg.opacity(110.0 / 255.0)))
            .child(icon(lucide::CHEVRON_DOWN, 14.0));
        let rows = |view: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let work = MenuItem::new("create-work", "Công việc").icon(lucide::SQUARE_CHECK).shortcut("Ctrl+N");
            let meeting = MenuItem::new("create-meeting", "Lịch hẹn").icon(lucide::CALENDAR_CLOCK);
            let mut rows = vec![
                Self::card_row(work, cx, |view, cx| view.new_task(TaskKind::Work, cx)),
                Self::card_row(meeting, cx, |view, cx| view.new_task(TaskKind::Appointment, cx)),
            ];
            if view.tasks.data.view.scope.is_some() {
                let section = MenuItem::new("create-section", "Mục mới").icon(lucide::LIST);
                rows.push(Self::card_row(section, cx, |view, _| {
                    view.tasks.fields.forget(TaskField::SectionName);
                    view.tasks.data.view.section_name = Some((None, String::new()));
                }));
            }
            rows.push(card_line(cx));
            let reload = MenuItem::new("create-reload", "Tải lại danh sách").icon(lucide::REFRESH);
            rows.push(Self::card_row(reload, cx, |view, _| view.tasks.data.reload()));
            rows
        };
        let arrow = self.with_task_card(KEY, arrow, 200.0, rows, window, cx);
        div().flex().flex_none().child(text).child(arrow).into_any_element()
    }

    /// Copies that were left behind, and a job that failed.
    fn tasks_notices(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut notices = Vec::new();
        let (uin, data) = (&self.account.uin, &self.tasks.data);
        if let Some(text) = data.files.cleanup_notice(uin) {
            let notice = Notice::new("tasks-cleanup", Tone::Warning, text.to_owned());
            let enabled = !data.loading && data.detail.editor.is_none();
            let again = Button::secondary("tasks-cleanup-again", "Thử dọn tệp lại").enabled(enabled);
            let again = again.on_click(cx.listener(|view, _, _, cx| view.clean_task_files(cx)));
            let pending = data.files.to_clean(uin).is_some();
            notices.push(if pending { notice.action(again) } else { notice }.into_any_element());
        }
        if !data.error.is_empty() {
            let notice = Notice::new("tasks-error", Tone::Danger, data.error.clone());
            let again = Button::secondary("tasks-again", "Thử lại").enabled(!data.loading);
            let again = again.on_click(cx.listener(|view, _, _, cx| {
                if let Some(job) = view.tasks.data.retry.clone() {
                    view.send_task_job(job, cx);
                }
            }));
            notices.push(if data.retry.is_some() { notice.action(again) } else { notice }.into_any_element());
        }
        notices
    }

    /// The question that waits for an answer, over the whole window.
    fn task_question(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let question = self.open_task_question(cx);
        match (&question, &self.tasks.asked) {
            (Some(_), None) => {
                self.tasks.asked = Some(window.focused(cx));
                self.tasks.question.focus(window, cx);
            }
            (None, Some(_)) => {
                if let Some(Some(before)) = self.tasks.asked.take() {
                    before.focus(window, cx);
                }
            }
            _ => {}
        }
        question
    }

    fn open_task_question(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let enabled = !self.tasks.data.loading;
        let focus = self.tasks.question.clone();
        if let Some(texts) = self.tasks.data.follow_ask.as_ref().map(FollowAsk::texts) {
            let answer = cx.listener(|view, choice: &DialogChoice, _, cx| {
                let choice = match choice {
                    DialogChoice::Cancel => FollowChoice::Neither,
                    DialogChoice::Confirm => FollowChoice::Only,
                    DialogChoice::Alternate => FollowChoice::All,
                };
                if let Some(job) = view.tasks.data.answer_follow_up(choice) {
                    view.send_task_job_or_say_busy(job, cx);
                }
                cx.notify();
            });
            let dialog =
                Dialog::new(&focus, texts.title, texts.body, texts.only, "Hủy", move |choice, window, cx| {
                    answer(&choice, window, cx);
                });
            return Some(dialog.alternate(texts.all).enabled(enabled).into_any_element());
        }
        if let Some(ask) = self.tasks.data.confirm_delete.clone() {
            let (title, body, targets) = (ask.title(), ask.body, ask.targets);
            let answer = cx.listener(move |view, choice: &DialogChoice, _, cx| {
                view.tasks.data.confirm_delete = None;
                if *choice == DialogChoice::Confirm {
                    view.send_task_job(TaskJob::Remove { targets: targets.clone() }, cx);
                }
                cx.notify();
            });
            let dialog = Dialog::new(&focus, title, body, "Xóa", "Hủy", move |choice, window, cx| {
                answer(&choice, window, cx);
            });
            return Some(dialog.danger().enabled(enabled).into_any_element());
        }
        if let Some(id) = self.tasks.data.view.delete_list {
            let Some((title, body)) = self.tasks.data.delete_list_question(id) else {
                self.tasks.data.view.delete_list = None;
                return None;
            };
            let answer = cx.listener(move |view, choice: &DialogChoice, _, cx| {
                view.tasks.data.view.delete_list = None;
                if *choice == DialogChoice::Confirm {
                    let op = crate::task_work::ListOp::DeleteList { id, move_to: None };
                    view.send_task_job(TaskJob::ListOp(op), cx);
                }
                cx.notify();
            });
            let dialog = Dialog::new(&focus, title, body, "Xóa danh sách", "Hủy", move |choice, window, cx| {
                answer(&choice, window, cx);
            });
            return Some(dialog.danger().enabled(enabled).into_any_element());
        }
        self.pane_question(&focus, cx)
    }

    /// Ask before `asked` are deleted.
    pub(super) fn ask_to_delete_tasks(&mut self, asked: &[&PersonalTask], cx: &mut Context<Self>) {
        let ask = DeleteAsk::new(asked, &self.tasks.data.tasks);
        self.tasks.data.ask_to_delete(ask);
        cx.notify();
    }

    /// Floating bar while tasks are ticked.
    fn task_bulk_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        super::tasks_list::bulk_bar(self, window, cx)
    }

    /// Ids and revisions of the ticked tasks.
    pub(super) fn picked_targets(&mut self) -> Vec<(i64, i64)> {
        self.tasks.data.picked().iter().filter_map(|task| task.id.map(|id| (id, task.revision))).collect()
    }

    /// Whether `state` shows its task as finished.
    pub(super) fn is_done(state: TaskState) -> bool {
        state == TaskState::Completed
    }
}

/// Line between groups of rows in a popover.
pub(super) fn card_line(cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(pt(6.0))
        .child(div().flex_1().h(pt(1.0)).bg(palette(cx).border))
        .into_any_element()
}
