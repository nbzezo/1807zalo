//! One task in the list, as a table row or a compact line, and on the board as a card; and the
//! right-click menu of both.

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, AnyElement, App, AppContext, ClipboardItem, Context, Div, ElementId, HighlightStyle, Hsla,
    InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString, Stateful, StatefulInteractiveElement,
    Styled, StyledText, Window,
};

use super::tasks_list::{RowMenu, SUBTASK_INDENT};
use super::tasks_nav::with_menu;
use super::tasks_page::Ghost;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::task_rows::{completion_job, Shown};
use crate::app_core::model::task_view::{RowKey, SendPick};
use crate::gpui_ui::components::context_menu::{menu_popup, Close, MenuLook, MenuRow, SubMenu};
use crate::gpui_ui::components::menu::{menu_divider, MenuItem};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, Palette};
use crate::personal_tasks::{PersonalTask, TaskKind, TaskPriority, TaskRepeat, TaskState};
use crate::task_work::{duplicate_task, task_as_text, TaskJob, TaskPatch};
use crate::ui_core::control_metrics::ROUND_CHECK;
use crate::ui_core::lucide;
use crate::ui_core::note_board::preview;
use crate::ui_core::task_board::{
    board_column, priority_name, state_name, task_message, DeadlineTone, TaskColumns, TaskGroup,
};
use crate::ui_core::task_words::{
    due_presets, row_notes, when_text, Cell, CellTone, RowFamily, CLOSED_STATES, OPEN_STATES, PRIORITIES,
};
use crate::ui_core::type_scale::TextRole;

const RECURRING_HINT: &str = "Mục lặp · trạng thái của kỳ đang xem. Mở mục để sửa cả lịch lặp.";
const MENU_WIDTH: f32 = 200.0;

/// A row dragged between sections.
pub(super) struct RowDrag {
    pub id: i64,
    pub revision: i64,
    pub section: Option<i64>,
}

/// A card dragged between columns of the board.
pub(super) struct CardDrag {
    pub id: i64,
    pub revision: i64,
    pub state: TaskState,
}

/// How a row sits in its list.
#[derive(Clone, Copy, Default)]
pub(super) struct RowShape {
    /// 1 for a subtask under its parent.
    pub depth: u8,
    /// Rows leave room for the arrow that folds subtasks.
    pub nest: bool,
    pub folded: bool,
    /// The row can be dragged onto another section.
    pub draggable: bool,
    /// The row has the box that ticks it.
    pub pickable: bool,
    /// Cells after the title; `None` for a compact row.
    pub columns: Option<TaskColumns>,
}

pub(super) fn tone_ink(pal: &Palette, tone: CellTone) -> Hsla {
    match tone {
        CellTone::Muted => pal.text_muted,
        CellTone::Normal => pal.text_secondary,
        CellTone::Accent => pal.primary_text,
        CellTone::Warning => pal.warning_fg,
        CellTone::Danger => pal.danger_text,
    }
}

/// Keeps a press on `control` from the row around it.
pub(super) fn on_top(control: impl IntoElement) -> Div {
    div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(control)
}

/// Round toggle of a finished task: whether it is on, and whether it can be turned.
pub(super) fn round_check(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    (on, enabled): (bool, bool),
    hint: Option<SharedString>,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let pal = palette(cx);
    let circle = div().flex().items_center().justify_center().size(pt(ROUND_CHECK)).rounded(pt(ROUND_CHECK * 0.5));
    let circle = match (on, enabled) {
        (true, _) => circle
            .bg(if enabled { pal.primary } else { pal.text_muted })
            .text_color(pal.primary_fg)
            .child(icon(lucide::CHECK, 12.0)),
        (false, true) => circle
            .border(pt(1.5))
            .border_color(pal.text_secondary)
            .group_hover("round-check", |el| el.border_color(pal.primary_text)),
        (false, false) => circle.border(pt(1.5)).border_color(pal.border),
    };
    let check = Press::new(id, name)
        .toggle(Role::CheckBox, on)
        .enabled(enabled)
        .radius(12.0)
        .tooltip(hint)
        .on_click(Some(on_click))
        .render(window, cx)
        .group("round-check")
        .justify_center()
        .size(pt(24.0))
        .child(circle);
    on_top(check).m(pt(-3.0))
}

/// Text of a finished task is struck through.
pub(super) fn title_ink(text: Div, closed: bool, pal: &Palette) -> Div {
    if closed {
        text.line_through().text_color(pal.text_muted)
    } else {
        text.text_color(pal.text_primary)
    }
}

impl Workspace {
    /// "Quá hạn 2 ngày · 2/5 · 2 tệp": the time in its tone, then the rest.
    fn row_meta(&self, shown: &Shown, family: RowFamily, table: bool, cx: &App) -> Option<Div> {
        let pal = palette(cx);
        let tasks = &self.tasks.data.tasks;
        let (series, task) = (&tasks[shown.index], shown.task(tasks));
        let closed = task.content.state.terminal();
        let time = when_text(task, shown.deadline, closed, chrono::Local::now().naive_local()).filter(|_| !table);
        let rest = row_notes(series, task, family, tasks, time.is_some(), table);
        if time.is_none() && rest.is_empty() {
            return None;
        }
        let rest = rest.join(" · ");
        let (text, colored) = match time {
            Some((time, tone)) => {
                let ink = HighlightStyle::color(tone_ink(&pal, <DeadlineTone as Into<CellTone>>::into(tone)));
                let lead = if rest.is_empty() { "" } else { " · " };
                (format!("{time}{lead}{rest}"), vec![(0..time.len(), ink)])
            }
            None => (rest, Vec::new()),
        };
        let line = div().min_w_0().role_text(TextRole::Caption).text_color(pal.text_secondary);
        Some(line.child(StyledText::new(text).with_highlights(colored)))
    }

    /// Flag of an urgent task and the colors of its labels.
    fn row_side(&self, id: &SharedString, task: &PersonalTask, window: &mut Window, cx: &mut App) -> Div {
        let pal = palette(cx);
        let ink = match task.content.priority {
            TaskPriority::Urgent => Some(pal.danger_text),
            TaskPriority::High => Some(pal.warning_fg),
            TaskPriority::Medium | TaskPriority::Low => None,
        };
        let labels: Vec<_> =
            self.label_catalog().iter().filter(|label| task.label_ids.contains(&label.id)).take(3).cloned().collect();
        let mut side = div().flex().flex_none().items_center().gap(pt(4.0)).h(pt(18.0));
        for label in labels.into_iter().rev() {
            let key = SharedString::from(format!("{id}-label-{}", label.id));
            let dot = div().id(key.clone()).flex_none().size(pt(8.0)).rounded(pt(4.0)).bg(solid(label.color));
            side = side.child(tooltip::attach(dot, key.into(), label.name.into(), window, cx));
        }
        if let Some(ink) = ink {
            let key = SharedString::from(format!("{id}-flag"));
            let flag = div().id(key.clone()).flex_none().text_color(ink).child(icon(lucide::FLAG, 14.0));
            let hint = format!("Ưu tiên {}", priority_name(task.content.priority).to_lowercase());
            side = side.child(tooltip::attach(flag, key.into(), hint.into(), window, cx));
        }
        side
    }

    /// Cells of the table row.
    fn row_cells(&self, columns: TaskColumns, task: &PersonalTask, deadline: TaskGroup, cx: &App) -> Vec<Div> {
        let pal = palette(cx);
        let now = chrono::Local::now().naive_local();
        let closed = task.content.state.terminal();
        let cell = |(column, _, width)| {
            let Cell { text, tone, dot } = Cell::of(column, task, self.label_catalog(), deadline, closed, now);
            let dot = dot.map(|color| div().flex_none().size(pt(8.0)).rounded(pt(4.0)).mr(pt(6.0)).bg(solid(color)));
            div()
                .flex()
                .flex_none()
                .items_center()
                .w(pt(width))
                .h(pt(20.0))
                .role_text(TextRole::Label)
                .text_color(tone_ink(&pal, tone))
                .children(dot)
                .child(div().min_w_0().truncate().child(written(text)))
        };
        columns.shown().into_iter().map(cell).collect()
    }

    /// One line of the list.
    pub(super) fn task_row(
        &self,
        shown: &Shown,
        shape: RowShape,
        family: RowFamily,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let data = &self.tasks.data;
        let (series, task) = (&data.tasks[shown.index], shown.task(&data.tasks));
        let Some(id) = series.id else { return div().into_any_element() };
        let at = shown.at;
        let key = SharedString::from(format!("task-row-{id}-{}", at.unwrap_or_default()));
        let (loading, recurring) = (data.loading, series.content.repeat != TaskRepeat::Once);
        let title = preview(&task.content.title, 100);
        let closed = task.content.state.terminal();
        let selected = data.detail.open_id() == Some(id);
        let picked = data.view.picked.contains(&id);
        let on_cursor = data.view.cursor == Some(RowKey { id, at });

        let indent = (shape.depth > 0).then(|| div().flex_none().w(pt(SUBTASK_INDENT - 10.0)));
        let arrow = (shape.nest && shape.depth == 0).then(|| match family.subtasks {
            Some((_, total)) => {
                let (glyph, name) = if shape.folded {
                    (lucide::CHEVRON_RIGHT, format!("Mở {total} việc con"))
                } else {
                    (lucide::CHEVRON_DOWN, format!("Thu gọn {total} việc con"))
                };
                let fold = Self::on_click(cx, move |view, _, cx| {
                    view.tasks.data.view.toggle_folded(id);
                    cx.notify();
                });
                let fold = Press::new((ElementId::from(key.clone()), "fold"), name.clone())
                    .tooltip(Some(name.into()))
                    .on_click(Some(fold))
                    .render(window, cx);
                let fold = fold.justify_center().w(pt(14.0)).h(pt(20.0)).text_color(pal.text_secondary);
                on_top(fold.child(icon(glyph, 12.0)))
            }
            None => div().flex_none().w(pt(14.0)),
        });
        let pick = shape.pickable.then(|| {
            let any = !data.view.picked.is_empty();
            let pick = Self::on_click(cx, move |view, _, cx| {
                view.tasks.data.view.toggle_picked(id);
                cx.notify();
            });
            let mark = div().flex().items_center().justify_center().size(pt(14.0)).rounded(pt(4.0));
            let mark = if picked {
                mark.bg(pal.primary).text_color(pal.primary_fg).child(icon(lucide::CHECK, 11.0))
            } else {
                mark.border(pt(1.5))
                    .border_color(pal.text_muted)
                    .when(!any, |el| el.invisible().group_hover("task-row", |el| el.visible()))
            };
            let pick = Press::new((ElementId::from(key.clone()), "pick"), format!("Chọn: {title}"))
                .toggle(Role::CheckBox, picked)
                .enabled(!loading)
                .radius(4.0)
                .on_click(Some(pick))
                .render(window, cx);
            on_top(pick.justify_center().size(pt(18.0)).child(mark))
        });
        let done = Self::is_done(task.content.state);
        let can_complete = !loading && task.content.state != TaskState::Cancelled && (!recurring || at.is_some());
        let job = completion_job(series, at, !done);
        let complete = Self::on_click(cx, move |view, _, cx| view.change_task(job.clone(), cx));
        let name = format!("Hoàn thành: {title}");
        let check =
            round_check((ElementId::from(key.clone()), "done"), name, (done, can_complete), None, complete, window, cx);

        let period = (recurring && at.is_some()).then(|| {
            let text = if closed { "Mở lại kỳ này" } else { "Hủy kỳ này" };
            let (revision, at_ms) = (task.revision, at.unwrap_or_default());
            let state = (!closed).then_some(TaskState::Cancelled);
            let change = Self::on_click(cx, move |view, _, cx| {
                view.change_task(Some(TaskJob::Period { id, revision, at_ms, state }), cx);
            });
            let link = Press::new((ElementId::from(key.clone()), "period"), text)
                .enabled(!loading)
                .tooltip(Some(RECURRING_HINT.into()))
                .on_click(Some(change))
                .render(window, cx);
            let link = link.role_text(TextRole::Caption).text_color(pal.primary_text).child(text);
            on_top(link).ml(pt(10.0))
        });
        let meta = self.row_meta(shown, family, shape.columns.is_some(), cx);
        let about = (meta.is_some() || period.is_some())
            .then(|| div().flex().flex_wrap().items_center().min_h(pt(19.0)).children(meta).children(period));
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(pt(80.0))
            .min_h(pt(28.0))
            .gap(pt(2.0))
            .child(title_ink(div().role_text(TextRole::Body), closed, &pal).child(written(title.clone())))
            .children(about);
        let end = match shape.columns {
            Some(columns) => div().flex().flex_none().gap(pt(TaskColumns::GAP)).children(self.row_cells(
                columns,
                task,
                shown.deadline,
                cx,
            )),
            None => self.row_side(&key, task, window, cx),
        };
        let open = cx.listener(move |view, _, _, cx| {
            if !view.tasks.data.loading {
                view.tasks.data.view.cursor = Some(RowKey { id, at });
                view.open_task(id, cx);
            }
        });
        let drag = RowDrag { id, revision: series.revision, section: series.content.section_id };
        let dragged = task.content.title.clone();
        let scroll = (on_cursor && data.view.scroll_cursor).then(|| self.scroll_to_row(cx));
        let row = div()
            .id(key.clone())
            .group("task-row")
            .role(Role::Button)
            .aria_label(format!("Mở công việc: {title}"))
            .relative()
            .flex()
            .gap(pt(10.0))
            .px(pt(8.0))
            .py(pt(6.0))
            .rounded(pt(8.0))
            .cursor_pointer()
            .map(|el| if selected || picked { el.bg(pal.bg_selected) } else { el.hover(|el| el.bg(pal.bg_hover)) })
            .when(on_cursor, |el| {
                let ring = div().absolute().inset_0().rounded(pt(8.0)).border(pt(1.0)).border_color(pal.primary);
                el.when(!selected && !picked, |el| el.bg(pal.bg_hover)).child(ring)
            })
            .when(shape.draggable && !loading, |el| {
                el.on_drag(drag, move |_, _, _, cx| cx.new(|_| Ghost::of(&dragged)))
            })
            .on_click(open)
            .children(indent)
            .children(arrow)
            .children(pick)
            .child(div().flex_none().w(pt(ROUND_CHECK)).h(pt(ROUND_CHECK)).child(check))
            .child(text)
            .child(end)
            .children(scroll);
        with_menu(row, (ElementId::from(key), "menu"), RowMenu::Task { id, at }, cx)
    }

    /// Bring the row this is drawn in into view.
    fn scroll_to_row(&self, cx: &Context<Self>) -> impl IntoElement {
        let (handle, view) = (self.tasks.list_scroll.clone(), cx.weak_entity());
        let place = move |row: gpui::Bounds<gpui::Pixels>, _: &mut Window, cx: &mut App| {
            let (area, mut offset) = (handle.bounds(), handle.offset());
            let by = if row.top() < area.top() {
                area.top() - row.top()
            } else if row.bottom() > area.bottom() {
                area.bottom() - row.bottom()
            } else {
                return;
            };
            offset.y += by;
            handle.set_offset(offset);
            let view = view.clone();
            cx.defer(move |cx| {
                let _ = view.update(cx, |_, cx| cx.notify());
            });
        };
        canvas(place, |_, (), _, _| ()).absolute().inset_0()
    }

    /// One card of the board.
    pub(super) fn board_card(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let data = &self.tasks.data;
        let (series, task) = (&data.tasks[shown.index], shown.task(&data.tasks));
        let Some(id) = series.id else { return div().into_any_element() };
        let at = shown.at;
        let key = SharedString::from(format!("task-card-{id}-{}", at.unwrap_or_default()));
        let title = preview(&task.content.title, 100);
        let closed = task.content.state.terminal();
        let selected = data.detail.open_id() == Some(id);
        let drag = CardDrag { id, revision: series.revision, state: board_column(task.content.state) };
        let dragged = task.content.title.clone();
        let meta = self.row_meta(shown, RowFamily::default(), false, cx);
        let meta = match meta {
            Some(meta) => meta.py(pt(3.0)),
            None => div().h(pt(9.0)),
        };
        let has_side =
            !task.label_ids.is_empty() || matches!(task.content.priority, TaskPriority::Urgent | TaskPriority::High);
        let side = self.row_side(&key, task, window, cx);
        let card: Stateful<Div> =
            div()
                .id(key.clone())
                .role(Role::Button)
                .aria_label(format!("Thẻ công việc: {title}"))
                .flex()
                .flex_col()
                .flex_none()
                .gap(pt(4.0))
                .px(pt(9.0))
                .py(pt(7.0))
                .rounded(pt(10.0))
                .border(pt(1.0))
                .border_color(pal.border)
                .cursor_grab()
                .map(|el| {
                    if selected {
                        el.bg(pal.bg_selected)
                    } else {
                        el.bg(pal.bg_elevated).hover(|el| el.bg(pal.bg_hover))
                    }
                })
                .when(!data.loading, |el| el.on_drag(drag, move |_, _, _, cx| cx.new(|_| Ghost::of(&dragged))))
                .on_click(cx.listener(move |view, _, _, cx| view.open_task(id, cx)))
                .child(title_ink(div().role_text(TextRole::Body), closed, &pal).child(written(title)))
                .child(meta)
                .child(div().flex().justify_end().h(pt(if has_side { 17.0 } else { 10.0 })).child(side));
        with_menu(card, (ElementId::from(key), "menu"), RowMenu::Task { id, at }, cx)
    }

    /// Open the picker of a conversation for `text`.
    pub(super) fn send_task_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.tasks.data.view.send = Some(SendPick { text, query: String::new() });
        cx.notify();
    }

    /// The right-click menu that is open.
    pub(super) fn render_task_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.tasks.menu.read(cx).is_open() {
            return None;
        }
        let state = self.tasks.menu.clone();
        let menu = state.clone();
        let close: Close = std::rc::Rc::new(move |window, cx| menu.update(cx, |menu, cx| menu.close(window, cx)));
        let (width, rows) = match self.tasks.menu_for.clone()? {
            RowMenu::Task { id, at } => (MENU_WIDTH, self.row_menu(id, at, &close, cx)),
            RowMenu::List(id) => self.list_menu(id, &close, cx),
            RowMenu::View(id) => self.view_menu(id, &close, cx),
        };
        menu_popup(&state, MenuLook::Popover, width, |_, _, _| rows, window, cx)
    }

    /// Rows of the menu of a task.
    fn row_menu(&self, id: i64, at: Option<i64>, close: &Close, cx: &mut Context<Self>) -> Vec<MenuRow> {
        let data = &self.tasks.data;
        let Some(series) = data.tasks.iter().find(|task| task.id == Some(id)) else { return Vec::new() };
        let projected = at.and_then(|at| crate::task_calendar::project(series, at).ok());
        let task = projected.as_ref().unwrap_or(series);
        let enabled = !data.loading;
        let target = (id, series.revision);
        let recurring = series.content.repeat != TaskRepeat::Once;
        let done = Self::is_done(task.content.state);
        let open = MenuItem::new("task-open", "Mở").icon(lucide::EXTERNAL_LINK).shortcut("Enter").enabled(enabled);
        let mut rows = vec![Self::menu_act(open, close, cx, move |view, cx| {
            view.tasks.data.view.cursor = Some(RowKey { id, at });
            view.open_task(id, cx);
        })];
        if let Some(job) = completion_job(series, at, !done) {
            let text = if done { "Bỏ hoàn thành" } else { "Hoàn thành" };
            let item = MenuItem::new("task-done", text).icon(lucide::CHECK).shortcut("Ctrl+Enter").enabled(enabled);
            rows.push(Self::menu_act(item, close, cx, move |view, cx| view.change_task(Some(job.clone()), cx)));
        }
        rows.push(menu_divider(cx).into());
        let choice = |item: MenuItem, patch: TaskPatch, cx: &mut Context<Self>| -> AnyElement {
            let close = close.clone();
            item.on_click(cx.listener(move |view, _, window, cx| {
                close(window, cx);
                view.patch_tasks(vec![target], patch.clone(), cx);
            }))
            .into_any_element()
        };
        let marked = |item: MenuItem, on: bool| if on { item.icon(lucide::CHECK) } else { item };
        let states = OPEN_STATES.into_iter().chain(CLOSED_STATES).filter(|state| !recurring || !state.terminal());
        let states = states.enumerate().map(|(place, state)| {
            let on = series.content.state == state;
            let item = MenuItem::new(("task-state", place), state_name(state)).enabled(enabled && !on);
            choice(marked(item, on), TaskPatch::State(state), cx)
        });
        let states: Vec<_> = states.collect();
        let priorities = PRIORITIES.into_iter().enumerate().map(|(place, priority)| {
            let on = series.content.priority == priority;
            let item = MenuItem::new(("task-priority", place), priority_name(priority)).enabled(enabled && !on);
            choice(marked(item, on), TaskPatch::Priority(priority), cx)
        });
        let priorities: Vec<_> = priorities.collect();
        let nested = |text: &'static str, rows| {
            MenuRow::Nested(SubMenu { glyph: "", text: text.into(), width: 180.0, rows, on_click: None })
        };
        rows.push(nested("Trạng thái", states));
        rows.push(nested("Ưu tiên", priorities));
        if !recurring {
            let appointment = series.content.kind == TaskKind::Appointment;
            let days = due_presets(chrono::Local::now().date_naive()).into_iter().enumerate();
            let days = days.filter(|(_, (_, day))| day.is_some() || !appointment).map(|(place, (name, day))| {
                choice(MenuItem::new(("task-due", place), name).enabled(enabled), TaskPatch::Due(day), cx)
            });
            let days: Vec<_> = days.collect();
            rows.push(nested("Hạn", days));
        }
        if let Some(source) = series.content.source.clone() {
            rows.push(menu_divider(cx).into());
            let item = MenuItem::new("task-source", "Mở tin gốc").icon(lucide::MESSAGE_SQUARE);
            rows.push(Self::menu_act(item, close, cx, move |view, cx| {
                if view.may_leave_task(false, cx) {
                    view.open_task_source(&source, cx);
                }
            }));
        }
        rows.push(menu_divider(cx).into());
        let copy = duplicate_task(series);
        let item = MenuItem::new("task-copy", "Nhân bản công việc").icon(lucide::PLUS).enabled(enabled);
        rows.push(Self::menu_act(item, close, cx, move |view, cx| {
            if view.may_leave_task(false, cx) {
                view.open_task_copy(copy.clone(), cx);
            }
        }));
        let text = task_as_text(series);
        let item = MenuItem::new("task-copy-text", "Sao chép nội dung").icon(lucide::COPY);
        rows.push(Self::menu_act(item, close, cx, move |_, cx| copy_task_text(text.clone(), cx)));
        rows.push(menu_divider(cx).into());
        if !recurring && !series.content.state.terminal() {
            let item = MenuItem::new("task-cancel", "Hủy công việc").icon(lucide::BAN).danger().enabled(enabled);
            rows.push(Self::menu_act(item, close, cx, move |view, cx| {
                view.patch_tasks(vec![target], TaskPatch::State(TaskState::Cancelled), cx);
            }));
        }
        let message = task_message(task, &chrono::Local);
        let item = MenuItem::new("task-send", "Gửi vào hội thoại…").icon(lucide::SEND);
        rows.push(Self::menu_act(item, close, cx, move |view, cx| view.send_task_text(message.clone(), cx)));
        let asked = series.clone();
        let item = MenuItem::new("task-delete", "Xóa công việc…").icon(lucide::TRASH_2).danger().enabled(enabled);
        rows.push(Self::menu_act(item, close, cx, move |view, cx| view.ask_to_delete_tasks(&[&asked], cx)));
        rows
    }
}

/// Put the text of a task on the clipboard.
pub(super) fn copy_task_text(text: String, cx: &mut Context<Workspace>) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    cx.emit(WorkspaceEvent::Told("Đã sao chép nội dung công việc.".to_owned()));
}
