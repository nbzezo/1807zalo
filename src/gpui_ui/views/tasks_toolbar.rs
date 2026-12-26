//! Search and filters above the tasks, and how the list is grouped, sorted and which columns it has.

use gpui::{
    div, AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::tasks_fields::TaskField;
use super::tasks_page::{caption, card_line, now_ms};
use super::workspace::Workspace;
use crate::app_core::model::task_view::PageView;
use crate::chat::Thread;
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, solid};
use crate::personal_tasks::{TaskFilter, TaskState};
use crate::ui_core::lucide;
use crate::ui_core::task_board::{priority_name, state_name, TaskColumn, TaskGrouping, TaskSort};
use crate::ui_core::task_words::{CLOSED_STATES, OPEN_STATES, PRIORITIES};
use crate::ui_core::type_scale::TextRole;

const FILTER_WIDTH: f32 = 300.0;
/// Height of the conversations offered in the filter.
const THREADS_HEIGHT: f32 = 150.0;
/// Most conversations offered there.
const THREADS_SHOWN: usize = 48;

/// Chip that opens a popover; `active` counts what is chosen in it.
pub(super) fn chip_with_card(key: &'static str, label: &str, active: usize, cx: &Context<Workspace>) -> Chip {
    let text = if active > 0 { format!("{label} · {active}") } else { label.to_owned() };
    let toggle = Workspace::task_card_toggle(key, cx);
    Chip::new(key, text, active > 0)
        .trailing(lucide::CHEVRON_DOWN)
        .on_click(move |event, window, cx| toggle(event, window, cx))
}

fn heading(text: &'static str, cx: &App) -> Div {
    div().role_text(TextRole::Caption).strong().text_color(palette(cx).text_muted).child(text)
}

fn chips(chips: impl IntoIterator<Item = AnyElement>) -> Div {
    div().flex().flex_wrap().gap(pt(6.0)).children(chips)
}

/// Put `value` into `choices`, or take it out.
fn toggle<T: PartialEq>(choices: &mut Vec<T>, value: T) {
    match choices.iter().position(|chosen| *chosen == value) {
        Some(at) => {
            choices.remove(at);
        }
        None => choices.push(value),
    }
}

/// The same for a whole group of states: all of them, or none.
fn toggle_group(choices: &mut Vec<TaskState>, group: &[TaskState]) {
    let all = group.iter().all(|state| choices.contains(state));
    choices.retain(|state| !group.contains(state));
    if !all {
        choices.extend_from_slice(group);
    }
}

/// Row of a menu that marks the choice in use.
pub(super) fn checked(id: (&'static str, usize), text: impl Into<SharedString>, on: bool) -> MenuItem {
    let item = MenuItem::new(id, text);
    if on {
        item.icon(lucide::CHECK)
    } else {
        item
    }
}

/// The same with room for the mark in every row.
pub(super) fn ticked(id: (&'static str, usize), text: impl Into<SharedString>, on: bool) -> MenuItem {
    MenuItem::new(id, text).icon(if on { lucide::CHECK } else { "" })
}

impl Workspace {
    fn filter_chip(
        id: (&'static str, usize),
        text: impl Into<SharedString>,
        on: bool,
        cx: &Context<Self>,
        change: impl Fn(&mut TaskFilter) + 'static,
    ) -> Chip {
        Chip::new(id, text, on).on_click(cx.listener(move |view, _, _, cx| {
            change(&mut view.tasks.data.view.filter);
            view.tasks.data.view.page = 0;
            cx.notify();
        }))
    }

    pub(super) fn tasks_toolbar(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let search_width = (width - 120.0).clamp(160.0, 420.0);
        let search = self.task_line(TaskField::Search, "Tìm tiêu đề, mô tả, checklist (/)", window, cx);
        let search = div().w(pt(search_width)).child(TextField::new(&search, "Tìm công việc").search());
        let active = self.tasks.data.view.active_filters();
        let filter = chip_with_card("tasks-filter", "Bộ lọc", active, cx);
        let filter = self.with_task_card("tasks-filter", filter, FILTER_WIDTH, Self::filter_rows, window, cx);
        let mut bar = div().flex().flex_none().flex_wrap().items_center().gap(pt(8.0)).child(search).child(filter);
        if self.tasks.data.view.page_view != PageView::List {
            return bar;
        }
        let view = &self.tasks.data.view;
        let name = |found: Option<&'static str>, otherwise| found.unwrap_or(otherwise);
        let group = TaskGrouping::ALL.iter().find(|(value, _)| *value == view.grouping).map(|(_, name)| *name);
        let sort = TaskSort::ALL.iter().find(|(value, _)| *value == view.sort).map(|(_, name)| *name);
        let group = chip_with_card("tasks-group", &format!("Nhóm: {}", name(group, "Hạn")), 0, cx);
        let sort = chip_with_card("tasks-sort", &format!("Sắp xếp: {}", name(sort, "Hạn gần nhất")), 0, cx);
        let columns = chip_with_card("tasks-columns", "Cột", 0, cx);
        let groups = |view: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let now = view.tasks.data.view.grouping;
            let row = |(at, (value, name)): (usize, (TaskGrouping, &'static str))| {
                Self::card_row(checked(("task-group", at), name, now == value), cx, move |view, _| {
                    view.tasks.data.view.grouping = value;
                    view.tasks.data.view.page = 0;
                })
            };
            TaskGrouping::ALL.into_iter().enumerate().map(row).collect()
        };
        bar = bar.child(self.with_task_card("tasks-group", group, 200.0, groups, window, cx));
        let sorts = |view: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let now = view.tasks.data.view.sort;
            let row = |(at, (value, name)): (usize, (TaskSort, &'static str))| {
                Self::card_row(checked(("task-sort", at), name, now == value), cx, move |view, _| {
                    view.tasks.data.view.sort = value;
                    view.tasks.data.view.page = 0;
                })
            };
            TaskSort::ALL.into_iter().enumerate().map(row).collect()
        };
        bar = bar.child(self.with_task_card("tasks-sort", sort, 200.0, sorts, window, cx));
        let cells = |view: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let columns = view.tasks.data.view.columns;
            let about = caption("Cột Tên công việc luôn hiện. Cửa sổ hẹp tự ẩn bớt cột.", cx).w(pt(200.0));
            let row = |(at, (column, name)): (usize, (TaskColumn, &'static str))| {
                let on = columns.get(column);
                let pick = cx.listener(move |view, _, _, cx| {
                    view.tasks.data.view.columns.set(column, !on);
                    cx.notify();
                });
                ticked(("task-column", at), name, on).on_click(pick).into_any_element()
            };
            let rows = TaskColumn::ALL.into_iter().enumerate().map(row);
            std::iter::once(about.into_any_element()).chain(rows).collect()
        };
        bar.child(self.with_task_card("tasks-columns", columns, 200.0, cells, window, cx))
    }

    /// The popover with every filter.
    fn filter_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let filter = self.tasks.data.view.filter.clone();
        let states = {
            let group = |id: usize, group: &'static [TaskState], name: &'static str| {
                let on = group.iter().all(|state| filter.states.contains(state));
                Self::filter_chip(("filter-states", id), name, on, cx, move |filter| {
                    toggle_group(&mut filter.states, group);
                })
                .into_any_element()
            };
            let one = |(at, state): (usize, TaskState)| {
                let on = filter.states.contains(&state);
                Self::filter_chip(("filter-state", at), state_name(state), on, cx, move |filter| {
                    toggle(&mut filter.states, state);
                })
                .into_any_element()
            };
            let mut row = vec![group(0, &OPEN_STATES, "Chưa xong")];
            row.extend(OPEN_STATES.into_iter().enumerate().map(one));
            row.push(group(1, &CLOSED_STATES, "Đã xong"));
            row
        };
        let priorities = PRIORITIES.into_iter().enumerate().map(|(at, priority)| {
            let on = filter.priorities.contains(&priority);
            Self::filter_chip(("filter-priority", at), priority_name(priority), on, cx, move |filter| {
                toggle(&mut filter.priorities, priority);
            })
            .into_any_element()
        });
        let priorities = chips(priorities);
        let catalog = self.label_catalog();
        let labels = if catalog.is_empty() {
            caption("Chưa có nhãn.", cx)
        } else {
            chips(catalog.iter().enumerate().map(|(at, label)| {
                let id = label.id;
                let on = filter.labels.contains(&id);
                Self::filter_chip(("filter-label", at), label.name.clone(), on, cx, move |filter| {
                    toggle(&mut filter.labels, id);
                })
                .dot(solid(label.color))
                .into_any_element()
            }))
        };
        let search = self.task_line(TaskField::ThreadQuery, "Tìm hội thoại", window, cx);
        let search = TextField::new(&search, "Tìm hội thoại để lọc công việc").search();
        let threads = self.filter_threads(cx);
        let active = self.tasks.data.view.active_filters();
        let any = active > 0 || !filter.query.is_empty();
        let clear = TextButton::new("filter-clear", None, "Bỏ lọc").enabled(any);
        let clear = clear.on_click(cx.listener(|view, _, _, cx| {
            view.tasks.data.view.filter = TaskFilter::default();
            view.tasks.data.view.page = 0;
            cx.notify();
        }));
        let data = &self.tasks.data;
        let shown =
            crate::task_work::visible_indices(&data.tasks, &data.view.filter, None, now_ms(), &chrono::Local).len();
        let told = caption(format!("{active} bộ lọc · {shown} công việc"), cx);
        let foot = div().flex().items_center().justify_between().child(clear).child(told);
        let body = div()
            .flex()
            .flex_col()
            .w(pt(FILTER_WIDTH))
            .gap(pt(6.0))
            .child(heading("Trạng thái", cx))
            .child(chips(states))
            .child(heading("Ưu tiên", cx))
            .child(priorities)
            .child(heading("Nhãn", cx))
            .child(labels)
            .child(heading("Hội thoại", cx))
            .child(search)
            .child(threads)
            .child(card_line(cx))
            .child(foot);
        vec![body.into_any_element()]
    }

    /// Conversations a task can come from or be about.
    fn filter_threads(&self, cx: &Context<Self>) -> impl IntoElement {
        let view = &self.tasks.data.view;
        let chosen = view.filter.thread_id.as_deref();
        let query = crate::vn_search::NameQuery::new(&view.thread_query);
        let row = |at: usize, name: String, id: Option<String>| {
            let on = chosen == id.as_deref();
            ticked(("filter-thread", at), name, on)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.tasks.data.view.filter.thread_id.clone_from(&id);
                    view.tasks.data.view.page = 0;
                    cx.notify();
                }))
                .into_any_element()
        };
        let locked = self.locked_threads(cx);
        let shown = |thread: &&Thread| !locked.contains(&thread.id) && query.matches(&thread.name);
        let found = self.data.threads.iter().filter(shown).take(THREADS_SHOWN);
        let rows: Vec<AnyElement> = std::iter::once(row(0, "Mọi hội thoại".to_owned(), None))
            .chain(found.enumerate().map(|(at, thread)| row(at + 1, thread.name.clone(), Some(thread.id.clone()))))
            .collect();
        div().id("filter-threads").flex().flex_col().max_h(pt(THREADS_HEIGHT)).overflow_y_scroll().children(rows)
    }
}
