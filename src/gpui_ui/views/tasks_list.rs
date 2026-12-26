//! The task list: rows in groups or sections, the boxes that add a task, and the bar for the
//! ticked ones.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, div, AnyElement, App, AppContext, ClickEvent, Context, Div, DragMoveEvent, Empty, InteractiveElement,
    IntoElement, MouseUpEvent, ParentElement, Pixels, Render, StatefulInteractiveElement, Styled, Window,
};

use super::tasks_fields::TaskField;
use super::tasks_page::{caption, scrolled};
use super::tasks_row::{RowDrag, RowShape};
use super::tasks_toolbar::chip_with_card;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::is_safe_uin;
use crate::app_core::model::task_quick::{QuickLine, QuickRead, QuickSlot};
use crate::app_core::model::task_rows::{completion_job, subtask_progress, ListRows, TaskRow};
use crate::gpui_ui::components::button::{Button, IconButton, TextButton};
use crate::gpui_ui::components::chip::{Badge, Chip};
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::notice::{empty_state, section_header, Notice, Tone};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px, solid, transparent};
use crate::labels::Label;
use crate::personal_tasks::{PersonalTask, TaskState};
use crate::task_work::{ListOp, TaskPatch};
use crate::ui_core::date_pick::day_word;
use crate::ui_core::lucide;
use crate::ui_core::note_board::{page_range, PAGE_SIZE};
use crate::ui_core::note_source::SourceCard;
use crate::ui_core::task_board::{
    priority_name, step, GroupKey, QuickView, TaskColumn, TaskColumns, TaskGroup, TaskGrouping,
};
use crate::ui_core::task_words::{due_presets, table_columns, RowFamily, PRIORITIES};
use crate::ui_core::type_scale::TextRole;

/// What the right-click menu of the page is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowMenu {
    /// A row or card: its task and the occurrence it shows.
    Task {
        id: i64,
        at: Option<i64>,
    },
    List(i64),
    View(i64),
}

/// Indent of a subtask under its parent.
pub(super) const SUBTASK_INDENT: f32 = 28.0;
/// Where the title of a row starts, for the header of the table.
const TITLE_AT: f32 = 8.0 + 18.0 + 10.0 + 22.0 + 10.0;

/// The edge of a table column that is dragged.
struct ColumnHold {
    column: TaskColumn,
    width: f32,
    /// Where the pointer took hold of it.
    from: Rc<Cell<Pixels>>,
}

impl Render for ColumnHold {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Runs `act` when the pointer is released, wherever that is.
pub(super) fn on_release(
    cx: &Context<Workspace>,
    act: fn(&mut Workspace, &mut Context<Workspace>),
) -> impl IntoElement {
    let view = cx.weak_entity();
    let listen = move |_, (), window: &mut Window, _: &mut App| {
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == gpui::DispatchPhase::Capture {
                let _ = view.update(cx, act);
            }
        });
    };
    canvas(|_, _, _| (), listen).absolute().size_0()
}

/// Chips under a line being typed: what it is understood as, and the switch that keeps the words
/// about time in the title.
pub(super) fn quick_preview(
    read: &QuickRead,
    when_off: bool,
    now: chrono::NaiveDateTime,
    catalog: &[Label],
    on_switch: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let QuickRead { parsed, due, names_when } = read;
    let pal = palette(cx);
    let mut chips = div().flex().flex_wrap().items_center().gap(pt(6.0));
    if let Some(due) = due {
        let hint = if parsed.has_when() { " · tự hiểu" } else { "" };
        let text = format!("{}, {}{hint}", day_word(due.date(), now.date()), due.format("%H:%M"));
        chips = chips.child(Badge::new("quick-due", lucide::CLOCK, text, true));
    }
    for label in catalog.iter().filter(|label| parsed.label_ids.contains(&label.id)) {
        let id = ("quick-label", label.id as u64);
        chips = chips.child(Badge::new(id, lucide::TAG, label.name.clone(), true).dot(solid(label.color)));
    }
    if let Some(priority) = parsed.priority {
        let text = format!("Ưu tiên {}", priority_name(priority).to_lowercase());
        chips = chips.child(Badge::new("quick-priority", lucide::FLAG, text, true));
    }
    if *names_when {
        let (text, tip) = if when_off {
            ("Hiểu ngày giờ", "Đọc lại ngày giờ trong dòng này")
        } else {
            ("Không phải ngày giờ", "Giữ nguyên các chữ ngày giờ trong tiêu đề")
        };
        let switch = Press::new("quick-when", text).tooltip(Some(tip.into())).on_click(Some(on_switch));
        let switch = switch.render(window, cx).role_text(TextRole::Label).text_color(pal.primary_text).child(text);
        chips = chips.child(switch);
    }
    chips
}

/// Title of a group; "Quá hạn" in the danger color.
fn group_title(key: &GroupKey, count: usize, cx: &App) -> Div {
    section_header(key.name.clone(), Some(count), key.group == Some(TaskGroup::Overdue), cx)
        .pt(pt(10.0))
        .min_h(pt(30.0))
}

fn plain_key(rank: i64, name: &str, group: Option<TaskGroup>) -> GroupKey {
    GroupKey { rank, name: name.to_owned(), group, color: None, section: None }
}

impl Workspace {
    fn tasks_of(&self, page: &ListRows, range: Range<usize>) -> Vec<crate::app_core::model::task_view::RowKey> {
        page.keys(&self.tasks.data.tasks, range, &self.tasks.data.view)
    }

    pub(super) fn render_task_list(
        &mut self,
        width: f32,
        nav: bool,
        now: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scope = self.tasks.data.view.scope;
        let grouping = self.tasks.data.view.effective_grouping();
        let quick = self.tasks.data.view.effective_quick();
        let entries = (!nav && scope.is_none()).then(|| self.quick_chips(cx));
        let (page, error) = match self.tasks.data.list_rows(self.label_catalog(), &self.data.threads, now) {
            Ok(page) => (page, None),
            Err(error) => (ListRows::default(), Some(Notice::new("tasks-list-error", Tone::Danger, error))),
        };
        let by_section = page.sections.is_some();
        let count = page.rows.len();
        let range = if by_section { 0..count } else { page_range(&mut self.tasks.data.view.page, count) };
        let pager = (count > PAGE_SIZE && !by_section).then(|| self.task_pager(&range, count, cx));
        let keys = self.tasks_of(&page, range.clone());
        let view = &mut self.tasks.data.view;
        view.visible_keys = keys;
        if view.cursor.is_some_and(|cursor| !view.visible_keys.contains(&cursor)) {
            view.cursor = None;
        }
        let row_width = width - crate::gpui_ui::scrolling::BAR_ROOM;
        let header = table_columns(self.tasks.data.view.columns, width).map(|columns| self.table_header(columns, cx));
        let mut rows: Vec<AnyElement> = Vec::new();
        let loaded = self.tasks.data.loaded;
        let by_deadline = grouping == TaskGrouping::Deadline;
        if by_section {
            self.section_groups(&page, row_width, &mut rows, window, cx);
        } else {
            if !by_deadline && range.start == 0 && loaded {
                let add = self.quick_box(QuickSlot::Group(None), window, cx);
                rows.push(div().mb(pt(4.0)).child(add).into_any_element());
            }
            let has_today = page.rows.iter().any(|row| row.key.group == Some(TaskGroup::Today));
            let today_missing =
                by_deadline && matches!(quick, QuickView::All | QuickView::Today) && range.start == 0 && !has_today;
            if today_missing && loaded {
                let late = page.rows.iter().take_while(|row| row.key.group == Some(TaskGroup::Overdue)).count();
                let late = late.min(range.len());
                self.task_group(&page, 0..late, row_width, &mut rows, window, cx);
                let today = plain_key(TaskGroup::Today as i64, TaskGroup::Today.name(), Some(TaskGroup::Today));
                rows.push(group_title(&today, 0, cx).into_any_element());
                rows.push(self.quick_box(QuickSlot::Group(Some(TaskGroup::Today)), window, cx));
                self.task_group(&page, late..range.end, row_width, &mut rows, window, cx);
            } else {
                self.task_group(&page, range.clone(), row_width, &mut rows, window, cx);
            }
        }
        if !page.done_open && page.done_count > 0 && range.end == count {
            rows.push(self.done_title(page.done_count, false, window, cx));
        }
        if count == 0 && page.done_count == 0 && loaded && !by_section {
            let hint = if scope.is_some() {
                "Danh sách chưa có công việc. Thêm ở ô phía trên."
            } else {
                "Thử bỏ bộ lọc hoặc thêm công việc ở nhóm Hôm nay."
            };
            rows.push(empty_state(lucide::CHECK_CHECK, "Không có công việc phù hợp", hint, cx).into_any_element());
        }
        self.tasks.data.view.scroll_cursor = false;
        let content = div().flex().flex_col().gap(pt(2.0)).children(rows);
        let handle = self.tasks.list_scroll.clone();
        let list = scrolled("tasks-list", &handle, content, window, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(pt(8.0))
            .children(entries)
            .children(error)
            .children(pager)
            .children(header)
            .child(list)
            .into_any_element()
    }

    /// "Việc của tôi" as chips, where the left column has no room.
    fn quick_chips(&self, cx: &Context<Self>) -> Div {
        let view = &self.tasks.data.view;
        let entries = QuickView::ALL.into_iter().zip(view.counts).enumerate();
        let chips = entries.filter_map(|(at, ((quick, name), count))| {
            let on = view.quick == quick;
            if quick != QuickView::All && count == 0 && !on {
                return None;
            }
            Some(Chip::new(("tasks-entry", at), format!("{name} {count}"), on).on_click(cx.listener(
                move |view, _, _, cx| {
                    view.tasks.data.view.quick = quick;
                    view.tasks.data.view.page = 0;
                    cx.notify();
                },
            )))
        });
        div().flex().flex_none().flex_wrap().gap(pt(8.0)).children(chips)
    }

    fn task_pager(&self, range: &Range<usize>, count: usize, cx: &Context<Self>) -> Div {
        let turn = |forward: bool| {
            cx.listener(move |view: &mut Self, _: &ClickEvent, _, cx| {
                let page = &mut view.tasks.data.view.page;
                *page = if forward { page.saturating_add(1) } else { page.saturating_sub(1) };
                view.tasks.list_scroll = gpui::ScrollHandle::new();
                cx.notify();
            })
        };
        let before = IconButton::new("tasks-page-before", lucide::CHEVRON_LEFT, "Trang trước").enabled(range.start > 0);
        let after = IconButton::new("tasks-page-after", lucide::CHEVRON_RIGHT, "Trang sau").enabled(range.end < count);
        let first = if count == 0 { 0 } else { range.start + 1 };
        let place = super::tasks_page::label_text(format!("{first}–{} / {count}", range.end), cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(8.0))
            .child(before.on_click(turn(false)))
            .child(place)
            .child(after.on_click(turn(true)))
    }

    /// Titles of the table columns. Dragging the left edge of one changes its width, a double click
    /// resets it.
    fn table_header(&self, columns: TaskColumns, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let drag = cx.listener(|view, event: &DragMoveEvent<ColumnHold>, window, cx| {
            let (column, width) = {
                let hold = event.drag(cx);
                (hold.column, hold.width - (event.event.position.x - hold.from.get()) / pt_px(1.0, window))
            };
            view.tasks.data.view.columns.set_width(column, width);
            cx.notify();
        });
        let cells = columns.shown().into_iter().map(|(column, name, width)| {
            let hold = ColumnHold { column, width, from: Rc::default() };
            let reset = cx.listener(move |view, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    view.tasks.data.view.columns.set_width(column, f32::from(column.default_width()));
                    view.keep_column_widths(cx);
                }
            });
            let line = div().h_full().w(pt(1.5)).group_hover("column-edge", |line| line.bg(pal.primary));
            let edge = div()
                .id(("task-column-edge", column.index()))
                .group("column-edge")
                .flex()
                .flex_none()
                .justify_center()
                .w(pt(TaskColumns::GAP))
                .h_full()
                .cursor_col_resize()
                .on_drag(hold, |hold, _, window, cx| {
                    hold.from.set(window.mouse_position().x);
                    let (column, width, from) = (hold.column, hold.width, hold.from.clone());
                    cx.new(|_| ColumnHold { column, width, from })
                })
                .on_click(reset)
                .child(line);
            let title = div().flex_none().w(pt(width)).truncate().child(name);
            div().flex().flex_none().items_center().h_full().child(edge).child(title)
        });
        let held = cx.has_active_drag().then(|| on_release(cx, Self::keep_column_widths));
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(24.0))
            .pl(pt(TITLE_AT))
            // The rows below leave room for the bar of the list.
            .pr(pt(8.0 + crate::gpui_ui::scrolling::BAR_ROOM))
            .border_b(pt(1.0))
            .border_color(pal.border)
            .role_text(TextRole::Caption)
            .strong()
            .text_color(pal.text_muted)
            .on_drag_move(drag)
            .child(div().flex_1().min_w_0().truncate().child("Tên công việc"))
            .children(cells)
            .children(held)
    }

    /// Remember the widths of the columns for this account.
    fn keep_column_widths(&mut self, cx: &mut Context<Self>) {
        let widths = self.tasks.data.view.columns.widths.to_vec();
        let uin = self.account.uin.clone();
        if !is_safe_uin(&uin) || self.settings.read(cx).task_column_widths_by_uin.get(&uin) == Some(&widths) {
            return;
        }
        self.settings.update(cx, |settings, _| {
            settings.task_column_widths_by_uin.insert(uin, widths);
            settings.save();
        });
        cx.notify();
    }

    /// Rows `range` of the page, with a title before each group and, by deadline, the box that adds
    /// to it after.
    fn task_group(
        &mut self,
        page: &ListRows,
        range: Range<usize>,
        width: f32,
        into: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let by_deadline = self.tasks.data.view.effective_grouping() == TaskGrouping::Deadline;
        let rows = page.rows.get(range).unwrap_or_default();
        let mut previous: Option<&GroupKey> = None;
        for (place, row) in rows.iter().enumerate() {
            if previous != Some(&row.key) {
                let count = page.rows.iter().filter(|other| other.key == row.key).count();
                into.push(if row.is_done() {
                    self.done_title(count, true, window, cx)
                } else {
                    group_title(&row.key, count, cx).into_any_element()
                });
                previous = Some(&row.key);
            }
            self.row_with_subtasks(page, row, width, into, window, cx);
            let is_last = rows.get(place + 1).is_none_or(|next| next.key != row.key);
            let group = row.key.group.filter(|group| by_deadline && is_last && group.takes_quick_add());
            if let Some(group) = group {
                let add = self.quick_box(QuickSlot::Group(Some(group)), window, cx);
                into.push(div().mb(pt(6.0)).child(add).into_any_element());
            }
        }
    }

    /// "Đã xong", which opens and closes its group.
    fn done_title(&self, count: usize, open: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let name = TaskGroup::Done.name();
        let (glyph, told) = if open {
            (lucide::CHEVRON_DOWN, format!("Thu gọn nhóm {name}"))
        } else {
            (lucide::CHEVRON_RIGHT, format!("Mở nhóm {name}, {count} mục"))
        };
        let turn = Self::on_click(cx, move |view, _, cx| {
            view.tasks.data.view.done_open = !open;
            cx.notify();
        });
        let title = Press::new("tasks-done", told).on_click(Some(turn)).render(window, cx);
        let title = title
            .gap(pt(4.0))
            .role_text(TextRole::Label)
            .strong()
            .text_color(pal.text_secondary)
            .child(icon(glyph, 13.0).text_color(pal.text_muted))
            .child(format!("{name}  {count}"));
        div().flex().pt(pt(6.0)).child(title.h(pt(20.0))).into_any_element()
    }

    /// One row, then its subtasks unless they are folded away.
    fn row_with_subtasks(
        &mut self,
        page: &ListRows,
        row: &TaskRow,
        width: f32,
        into: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tasks = &self.tasks.data.tasks;
        let series = &tasks[row.shown.index];
        let id = series.id;
        let folded = id.is_some_and(|id| self.tasks.data.view.folded.contains(&id));
        let subtasks = id.and_then(|id| subtask_progress(tasks, id));
        let parent = series.content.parent_id.filter(|_| !page.nest);
        let parent = parent.and_then(|parent| tasks.iter().find(|task| task.id == Some(parent)));
        let parent = parent.map(|parent| parent.content.title.clone());
        let columns = self.tasks.data.view.columns;
        let shape = RowShape {
            depth: 0,
            nest: page.nest,
            folded,
            draggable: page.sections.is_some(),
            pickable: true,
            columns: table_columns(columns, width),
        };
        let family = RowFamily { subtasks, parent_title: parent.as_deref() };
        into.push(self.task_row(&row.shown, shape, family, window, cx));
        if folded {
            return;
        }
        for kid in id.and_then(|id| page.children.get(&id)).into_iter().flatten() {
            let columns = table_columns(columns, width - SUBTASK_INDENT);
            let shape = RowShape { depth: 1, nest: true, pickable: true, columns, ..RowShape::default() };
            into.push(self.task_row(&kid.shown, shape, RowFamily::default(), window, cx));
        }
    }

    /// The open list by its sections: loose rows, every section with its menu and box, then a box
    /// for a new section and the finished rows.
    fn section_groups(
        &mut self,
        page: &ListRows,
        width: f32,
        into: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sections = page.sections.clone().unwrap_or_default();
        let in_section =
            |section: Option<i64>| page.rows.iter().filter(move |row| !row.is_done() && row.key.section == section);
        let loose = in_section(None).count();
        if loose > 0 || sections.is_empty() {
            let mut block = vec![group_title(&plain_key(0, "Chưa xếp mục", None), loose, cx).into_any_element()];
            for row in in_section(None) {
                self.row_with_subtasks(page, row, width, &mut block, window, cx);
            }
            block.push(self.quick_box(QuickSlot::Section(None), window, cx));
            into.push(Self::section_block(None, block, cx));
        }
        for (id, name) in &sections {
            let count = in_section(Some(*id)).count();
            let mut block = vec![self.section_title(*id, name, count, window, cx)];
            for row in in_section(Some(*id)) {
                self.row_with_subtasks(page, row, width, &mut block, window, cx);
            }
            block.push(self.quick_box(QuickSlot::Section(Some(*id)), window, cx));
            into.push(div().pt(pt(6.0)).child(Self::section_block(Some(*id), block, cx)).into_any_element());
        }
        into.push(div().pt(pt(8.0)).child(self.new_section(window, cx)).into_any_element());
        let done: Vec<&TaskRow> = page.rows.iter().filter(|row| row.is_done()).collect();
        if !done.is_empty() {
            into.push(self.done_title(done.len(), true, window, cx));
            for row in done {
                self.row_with_subtasks(page, row, width, into, window, cx);
            }
        }
    }

    /// The rows of one section, onto which a row of another one can be dropped.
    fn section_block(section: Option<i64>, rows: Vec<AnyElement>, cx: &Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let dropped = cx.listener(move |view, drag: &RowDrag, _, cx| {
            if drag.section != section {
                view.patch_tasks(vec![(drag.id, drag.revision)], TaskPatch::Section(section), cx);
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(pt(2.0))
            .m(pt(-1.5))
            .border(pt(1.5))
            .border_color(transparent())
            .rounded(pt(8.0))
            .drag_over::<RowDrag>(
                move |style, drag, _, _| {
                    if drag.section == section {
                        style
                    } else {
                        style.border_color(pal.primary)
                    }
                },
            )
            .on_drop(dropped)
            .children(rows)
            .into_any_element()
    }

    /// Name and count of a section with its menu, or the box that renames it.
    fn section_title(
        &mut self,
        id: i64,
        name: &str,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if matches!(self.tasks.data.view.section_name, Some((Some(renamed), _)) if renamed == id) {
            return self.section_name_box("Tên mục", window, cx);
        }
        let key = format!("section-{id}");
        let more = IconButton::new(("section-menu", id as u64), lucide::ELLIPSIS, format!("Thao tác với mục {name}"));
        let more = more.enabled(!self.tasks.data.loading).active(self.tasks.card.is(&key));
        let more = more.on_click({
            let toggle = Self::task_card_toggle(key.clone(), cx);
            move |event, window, cx| toggle(event, window, cx)
        });
        let named = name.to_owned();
        let rows = move |_: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let rename = MenuItem::new("section-rename", "Đổi tên mục").icon(lucide::PENCIL);
            let delete = MenuItem::new("section-delete", "Xóa mục").icon(lucide::TRASH_2).danger();
            vec![
                Self::card_row(rename, cx, move |view, cx| {
                    view.start_task_name(TaskField::SectionName, Some((id, named.clone())), cx);
                }),
                Self::card_row(delete, cx, move |view, cx| {
                    view.change_task_lists(ListOp::DeleteSection { id }, cx);
                }),
            ]
        };
        let more = self.with_task_card(&key, more, 220.0, rows, window, cx);
        let title = group_title(&plain_key(1, name, None), count, cx);
        div().flex().items_center().gap(pt(8.0)).child(title).child(more).into_any_element()
    }

    fn section_name_box(&mut self, hint: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_new = !self.tasks.fields.has(TaskField::SectionName);
        let line = self.task_box(TaskField::SectionName, hint, hint, window, cx);
        if is_new {
            self.focus_task_field(TaskField::SectionName, window, cx);
        }
        line.into_any_element()
    }

    fn new_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if matches!(self.tasks.data.view.section_name, Some((None, _))) {
            return self.section_name_box("Tên mục mới, vd: Thanh toán", window, cx);
        }
        let add = TextButton::new("section-new", Some(lucide::PLUS), "Thêm mục").enabled(!self.tasks.data.loading);
        let add = add.on_click(cx.listener(|view, _, _, cx| view.start_task_name(TaskField::SectionName, None, cx)));
        div().flex().child(add).into_any_element()
    }

    /// "Thêm công việc" at the end of a group; once clicked, the box to type a task in.
    fn quick_box(&mut self, slot: QuickSlot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        if self.tasks.data.quick.slot != Some(slot) {
            let open = Self::on_click(cx, move |view, _, cx| {
                view.tasks.fields.forget(TaskField::Quick);
                view.tasks.data.quick.open(slot);
                cx.notify();
            });
            let id = gpui::SharedString::from(format!("quick-add-{}", slot.key()));
            let add = Press::new(id, "Thêm công việc").on_click(Some(open)).render(window, cx);
            let add = add.gap(pt(3.0)).h(pt(21.0)).role_text(TextRole::Label).text_color(pal.text_secondary);
            let add = add.child(icon(lucide::PLUS, 12.0)).child("Thêm công việc");
            return div().flex().child(add).into_any_element();
        }
        let now = chrono::Local::now().naive_local();
        let enabled = !self.tasks.data.loading;
        let line = self.task_plain(
            TaskField::Quick,
            "Nhập tiêu đề… vd: Gọi khách mai 9h #khách !cao",
            "Tiêu đề công việc mới",
            TextRole::Body,
            window,
            cx,
        );
        let focused = self.is_task_field_focused(TaskField::Quick, window, cx);
        let text = self.tasks.data.quick.text.trim().to_owned();
        let when_off = self.tasks.data.quick.when_off;
        let read = QuickRead::of(&text, slot.date(now.date()), now, self.label_catalog(), !when_off);
        let switch = Self::on_click(cx, |view, _, cx| {
            let off = &mut view.tasks.data.quick.when_off;
            *off = !*off;
            cx.notify();
        });
        let catalog = self.label_catalog().to_vec();
        let preview = quick_preview(&read, when_off, now, &catalog, switch, window, cx);
        let ready = enabled && !text.is_empty();
        let add = Button::primary("quick-add", "Thêm").enabled(ready);
        let add = add.on_click(cx.listener(|view, _, _, cx| view.submit_quick_task(false, cx)));
        let detail = TextButton::new("quick-detail", None, "Mở chi tiết").enabled(ready);
        let detail = detail.on_click(cx.listener(|view, _, _, cx| view.submit_quick_task(true, cx)));
        let cancel = IconButton::new("quick-cancel", lucide::X, "Hủy thêm nhanh (Esc)");
        let cancel = cancel.on_click(cx.listener(|view, _, _, cx| {
            view.tasks.data.quick.close();
            cx.notify();
        }));
        let actions = div().flex().items_center().gap(pt(8.0)).child(add).child(detail);
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(pt(6.0))
            .px(pt(9.0))
            .py(pt(7.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(if focused { pal.primary } else { pal.border })
            .rounded(pt(8.0))
            .child(div().flex().child(line))
            .child(preview)
            .child(actions.child(div().flex_1()).child(cancel))
            .into_any_element()
    }

    /// Store what is typed in the open box; `open` shows the task afterwards.
    pub(super) fn submit_quick_task(&mut self, open: bool, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        let Some(slot) = self.tasks.data.quick.slot else { return };
        if self.tasks.data.quick.text.trim().is_empty() || self.tasks.data.loading {
            return;
        }
        if open && self.tasks.data.detail.editor.is_some() && !self.may_leave_task(false, cx) {
            return;
        }
        let today = chrono::Local::now().date_naive();
        let line = self.tasks.data.quick.line(slot, self.tasks.data.view.scope, open, today);
        if let Err(error) = self.save_quick_task(&line, cx) {
            self.tasks.data.error = error;
        }
        cx.notify();
    }

    /// Store a task typed in one of the boxes. The text stays until that succeeds.
    pub(super) fn save_quick_task(&mut self, line: &QuickLine, cx: &mut Context<Self>) -> Result<(), String> {
        let catalog = self.label_catalog().to_vec();
        let job = self.tasks.data.quick_job(line, &self.account.uin, &catalog)?;
        self.send_task_job(job, cx);
        self.tasks.data.quick_started(line)
    }

    /// Move the keyboard to the row above or below; the open task follows when nothing changed.
    pub(super) fn step_task(&mut self, up: bool, cx: &mut Context<Self>) {
        let data = &mut self.tasks.data;
        let next = step(&data.view.visible_keys, data.view.cursor.as_ref(), if up { -1 } else { 1 });
        let Some(next) = next else { return };
        data.view.cursor = Some(next);
        data.view.scroll_cursor = true;
        let follows = data
            .detail
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.dirty() && editor.task.id.is_some() && editor.task.id != Some(next.id));
        if follows {
            self.open_task(next.id, cx);
        }
    }

    pub(super) fn complete_task_at_cursor(&mut self, cx: &mut Context<Self>) {
        let data = &self.tasks.data;
        let Some(cursor) = data.view.cursor else { return };
        let Some(series) = data.tasks.iter().find(|task| task.id == Some(cursor.id)) else { return };
        let shown = cursor.at.and_then(|at| crate::task_calendar::project(series, at).ok());
        let done = Self::is_done(shown.as_ref().unwrap_or(series).content.state);
        let job = completion_job(series, cursor.at, !done);
        self.change_task(job, cx);
    }

    /// Open the conversation a task was made from, at its message.
    pub(super) fn open_task_source(&mut self, source: &crate::personal_notes::MessageSource, cx: &mut Context<Self>) {
        if SourceCard::of(&self.data.threads, source).problem.is_some() {
            let told = "Tin gốc chưa khả dụng. Hãy đồng bộ và thử lại.";
            return cx.emit(WorkspaceEvent::Told(told.to_owned()));
        }
        let (thread, message) = (source.thread_id.clone(), source.message_id.clone());
        if self.open_by_id(&thread, cx) {
            self.open_message(&message, None, cx);
        }
    }
}

/// The bar while tasks are ticked: complete, priority, deadline, label, cancel, delete.
pub(super) fn bulk_bar(view: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let pal = palette(cx);
    let count = view.picked_targets().len();
    let enabled = !view.tasks.data.loading;
    let patch = |id: &'static str, text: &'static str, patch: TaskPatch| {
        Button::secondary(id, text).enabled(enabled).on_click(cx.listener(move |view, _, _, cx| {
            let targets = view.picked_targets();
            view.patch_tasks(targets, patch.clone(), cx);
        }))
    };
    let done = patch("bulk-done", "Hoàn thành", TaskPatch::Complete(true));
    let cancel = patch("bulk-cancel", "Hủy công việc", TaskPatch::State(TaskState::Cancelled));
    let row = move |item: MenuItem, patch: TaskPatch, cx: &Context<Workspace>| {
        Workspace::card_row(item.enabled(enabled), cx, move |view, cx| {
            let targets = view.picked_targets();
            view.patch_tasks(targets, patch.clone(), cx);
        })
    };
    let priority = chip_with_card("bulk-priority", "Ưu tiên", 0, cx);
    let priorities = move |_: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
        let rows = PRIORITIES.into_iter().enumerate();
        rows.map(|(at, priority)| {
            let item = MenuItem::new(("bulk-priority-row", at), priority_name(priority));
            row(item, TaskPatch::Priority(priority), cx)
        })
        .collect()
    };
    let priority = view.with_task_card("bulk-priority", priority, 200.0, priorities, window, cx);
    let due = chip_with_card("bulk-due", "Hạn", 0, cx);
    let dues = move |_: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
        let rows = due_presets(chrono::Local::now().date_naive()).into_iter().enumerate();
        rows.map(|(at, (name, day))| row(MenuItem::new(("bulk-due-row", at), name), TaskPatch::Due(day), cx)).collect()
    };
    let due = view.with_task_card("bulk-due", due, 200.0, dues, window, cx);
    let label = chip_with_card("bulk-label", "Gắn nhãn", 0, cx);
    let labels = move |view: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
        if view.label_catalog().is_empty() {
            return vec![caption("Chưa có nhãn.", cx).into_any_element()];
        }
        let rows = view.label_catalog().iter().enumerate();
        rows.map(|(at, label)| {
            let item = MenuItem::new(("bulk-label-row", at), label.name.clone()).icon(lucide::TAG);
            row(item, TaskPatch::AddLabel(label.id), cx)
        })
        .collect()
    };
    let label = view.with_task_card("bulk-label", label, 200.0, labels, window, cx);
    let page = TextButton::new("bulk-page", None, "Chọn cả trang").enabled(enabled);
    let page = page.on_click(cx.listener(|view, _, _, cx| {
        let view = &mut view.tasks.data.view;
        let keys: Vec<i64> = view.visible_keys.iter().map(|key| key.id).collect();
        view.picked.extend(keys);
        cx.notify();
    }));
    let delete = Button::secondary("bulk-delete", "Xóa…").enabled(enabled);
    let delete = delete.on_click(cx.listener(|view, _, _, cx| {
        let picked: Vec<PersonalTask> = view.tasks.data.picked().into_iter().cloned().collect();
        view.ask_to_delete_tasks(&picked.iter().collect::<Vec<_>>(), cx);
    }));
    let clear = IconButton::new("bulk-clear", lucide::X, "Bỏ chọn (Esc)");
    let clear = clear.on_click(cx.listener(|view, _, _, cx| {
        view.tasks.data.view.picked.clear();
        cx.notify();
    }));
    let count =
        div().role_text(TextRole::Label).strong().text_color(pal.text_primary).child(format!("Đã chọn {count}"));
    div()
        .flex()
        .items_center()
        .gap(pt(8.0))
        .px(pt(12.0))
        .py(pt(8.0))
        .bg(pal.bg_elevated)
        .border(pt(1.0))
        .border_color(pal.border)
        .rounded(pt(12.0))
        .shadow(popup_shadow(&pal, window))
        .occlude()
        .child(count)
        .child(page)
        .child(done)
        .child(priority)
        .child(due)
        .child(label)
        .child(cancel)
        .child(delete)
        .child(clear)
        .into_any_element()
}
