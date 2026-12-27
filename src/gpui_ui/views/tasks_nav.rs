//! Left column of the Tasks page: "Việc của tôi", the task lists and the saved filters.

use gpui::{
    div, AnyElement, App, ClickEvent, Context, Div, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::tasks_fields::TaskField;
use super::tasks_list::RowMenu;
use super::tasks_page::caption;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::gpui_ui::components::button::IconButton;
use crate::gpui_ui::components::context_menu::{Close, MenuRow, SubMenu};
use crate::gpui_ui::components::menu::{menu_divider, MenuItem, NavItem, NavMark};
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid, through};
use crate::task_lists::{TaskList, TaskView, LIST_COLORS};
use crate::task_work::{ListOp, TaskJob};
use crate::ui_core::lucide;
use crate::ui_core::task_board::QuickView;
use crate::ui_core::task_words::LIST_COLOR_NAMES;
use crate::ui_core::type_scale::TextRole;

pub(super) const NAV_WIDTH: f32 = 224.0;
const PAD: (f32, f32) = (10.0, 14.0);
/// Icons of [`QuickView::ALL`].
const QUICK_ICONS: [&str; 7] = [
    lucide::LIST_CHECKS,
    lucide::SUN,
    lucide::CALENDAR,
    lucide::CLOCK,
    lucide::MESSAGE_SQUARE,
    lucide::CIRCLE_DOT,
    lucide::CHECK_CHECK,
];
const LIST_MENU_WIDTH: f32 = 200.0;
const VIEW_MENU_WIDTH: f32 = 250.0;

fn heading(text: &'static str, cx: &App) -> Div {
    caption(text, cx).flex_1().min_w_0().truncate().pl(pt(8.0))
}

fn hint(text: &'static str, cx: &App) -> Div {
    caption("", cx).flex().items_center().h(pt(20.0)).px(pt(8.0)).child(one_line(text))
}

/// Opens the menu of a row on a right click.
pub(super) fn with_menu(
    row: impl IntoElement,
    id: impl Into<gpui::ElementId>,
    menu: RowMenu,
    cx: &Context<Workspace>,
) -> AnyElement {
    let open = cx.listener(move |view, event: &MouseDownEvent, window, cx| {
        cx.stop_propagation();
        view.open_task_menu(menu.clone(), event.position, window, cx);
    });
    div().id(id).min_w_0().on_mouse_down(MouseButton::Right, open).child(row).into_any_element()
}

impl Workspace {
    pub(super) fn open_task_menu(
        &mut self,
        menu: RowMenu,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tasks.card.close(window, cx);
        self.tasks.menu_for = Some(menu);
        self.tasks.menu.update(cx, |menu, cx| menu.open(at, window, cx));
        cx.notify();
    }

    pub(super) fn render_tasks_nav(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let enabled = !self.tasks.data.loading;
        let title = div()
            .flex_1()
            .relative()
            .top(pt(-4.0))
            .role_text(TextRole::Title)
            .strong()
            .text_color(pal.text_primary)
            .child("Công việc");
        let add = IconButton::new("tasks-capture", lucide::PLUS, "Thêm nhanh công việc (Ctrl+J)").enabled(enabled);
        let add = add.on_click(cx.listener(|_, _, _, cx| cx.emit(WorkspaceEvent::CaptureTask)));
        let fold = IconButton::new("tasks-fold-nav", lucide::CHEVRON_LEFT, "Thu gọn cột");
        let fold = fold.on_click(cx.listener(|view, _, _, cx| {
            view.tasks.data.view.nav_open = false;
            cx.notify();
        }));
        let head = div().flex().flex_none().items_center().gap(pt(4.0)).pl(pt(4.0)).child(title).child(add).child(fold);
        let mine = self.quick_entries(cx);
        let lists = self.nav_lists(window, cx);
        let views = self.nav_views(window, cx);
        let handle = window.use_keyed_state("tasks-nav-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let rows = div()
            .id("tasks-nav-rows")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(pt(2.0))
            .overflow_y_scroll()
            .track_scroll(&handle)
            .child(hint("Việc của tôi", cx))
            .children(mine)
            .children(lists)
            .children(views);
        let labels = NavItem::new("tasks-labels", NavMark::Icon(lucide::TAG), "Quản lý phân loại", false);
        let labels =
            labels.on_click(cx.listener(|_, _, _, cx| cx.emit(WorkspaceEvent::ManageLabels { create: false })));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(NAV_WIDTH))
            .h_full()
            .px(pt(PAD.0 - 1.0))
            .py(pt(PAD.1 - 1.0))
            .bg(through(&pal, pal.bg_sidebar))
            .border(pt(1.0))
            .border_color(through(&pal, pal.border))
            .child(head)
            .child(div().flex_none().h(pt(13.0)))
            .child(rows)
            .child(labels)
            .into_any_element()
    }

    fn quick_entries(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let view = &self.tasks.data.view;
        let entries = QuickView::ALL.into_iter().zip(view.counts).zip(QUICK_ICONS).enumerate();
        entries
            .map(|(index, (((quick, name), count), glyph))| {
                let selected = view.scope.is_none() && view.quick == quick;
                let item = NavItem::new(("tasks-quick", index), NavMark::Icon(glyph), name, selected);
                let item = if quick == QuickView::Done { item } else { item.count(count, quick == QuickView::Overdue) };
                item.on_click(cx.listener(move |view, _, _, cx| {
                    if !selected {
                        view.tasks.data.view.open_quick(quick);
                        cx.notify();
                    }
                }))
                .into_any_element()
            })
            .collect()
    }

    /// Box for the name of something new or renamed.
    fn name_box(
        &mut self,
        field: TaskField,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_new = !self.tasks.fields.has(field);
        let line = self.task_box(field, hint, hint, window, cx);
        if is_new {
            self.focus_task_field(field, window, cx);
        }
        line.into_any_element()
    }

    /// Start typing a name: `Some` renames what has this id and name.
    pub(super) fn start_task_name(&mut self, field: TaskField, renamed: Option<(i64, String)>, cx: &mut Context<Self>) {
        let named = match renamed {
            Some((id, name)) => (Some(id), name),
            None => (None, String::new()),
        };
        self.tasks.fields.forget(field);
        let view = &mut self.tasks.data.view;
        match field {
            TaskField::ListName => view.list_name = Some(named),
            TaskField::SectionName => view.section_name = Some(named),
            TaskField::ViewName => view.view_name = Some(named),
            _ => {}
        }
        cx.notify();
    }

    /// Enter in one of those boxes. An empty name gives up.
    pub(super) fn submit_task_name(&mut self, field: TaskField, cx: &mut Context<Self>) {
        let color = self.tasks.data.next_list_color();
        let view = &mut self.tasks.data.view;
        let slot = match field {
            TaskField::ListName => &mut view.list_name,
            TaskField::SectionName => &mut view.section_name,
            _ => &mut view.view_name,
        };
        let Some((id, text)) = slot.as_ref() else { return };
        let (id, name) = (*id, text.trim().to_owned());
        if name.is_empty() {
            *slot = None;
            return;
        }
        let op = match (field, id) {
            (TaskField::ListName, None) => ListOp::CreateList { name, color },
            (TaskField::ListName, Some(id)) => ListOp::RenameList { id, name },
            (TaskField::SectionName, None) => match view.scope {
                Some(list) => ListOp::CreateSection { list, name },
                None => return,
            },
            (TaskField::SectionName, Some(id)) => ListOp::RenameSection { id, name },
            (_, None) => ListOp::SaveView { name, payload: view.payload() },
            (_, Some(id)) => ListOp::RenameView { id, name },
        };
        self.change_task_lists(op, cx);
    }

    pub(super) fn change_task_lists(&mut self, op: ListOp, cx: &mut Context<Self>) {
        self.send_task_job_or_say_busy(TaskJob::ListOp(op), cx);
    }

    /// "Danh sách công việc": each list with its color and open tasks, then the archived ones.
    fn nav_lists(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let data = &self.tasks.data;
        let enabled = data.catalog_loaded && !data.loading;
        let add = IconButton::new("tasks-new-list", lucide::PLUS, "Danh sách mới").enabled(enabled);
        let add = add.on_click(cx.listener(|view, _, _, cx| view.start_task_name(TaskField::ListName, None, cx)));
        let head =
            div().flex().items_center().mt(pt(8.0)).mb(pt(4.0)).child(heading("Danh sách công việc", cx)).child(add);
        let mut rows = vec![head.into_any_element()];
        let is_new = matches!(data.view.list_name, Some((None, _)));
        let none = data.catalog_loaded && data.lists.iter().all(|list| list.archived) && data.view.list_name.is_none();
        let (archived, open): (Vec<_>, Vec<_>) = data.lists.iter().cloned().partition(|list| list.archived);
        let shows_archived = data.view.show_archived;
        if is_new {
            rows.push(self.name_box(TaskField::ListName, "Tên danh sách, vd: Dự án Minh An", window, cx));
        }
        if none {
            rows.push(hint("Gom công việc theo dự án hoặc khách hàng.", cx).into_any_element());
        }
        rows.extend(open.iter().map(|list| self.nav_list_row(list, window, cx)));
        if !archived.is_empty() {
            let text = format!("Đã lưu trữ ({})", archived.len());
            let glyph = if shows_archived { lucide::CHEVRON_DOWN } else { lucide::ARCHIVE };
            let item = NavItem::new("tasks-archived", NavMark::Icon(glyph), text, false);
            let item = item.on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                let shown = &mut view.tasks.data.view.show_archived;
                *shown = !*shown;
                cx.notify();
            }));
            rows.push(item.into_any_element());
            if shows_archived {
                rows.extend(archived.iter().map(|list| self.nav_list_row(list, window, cx)));
            }
        }
        rows
    }

    fn nav_list_row(&mut self, list: &TaskList, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = list.id;
        if matches!(self.tasks.data.view.list_name, Some((Some(renamed), _)) if renamed == id) {
            return self.name_box(TaskField::ListName, "Tên danh sách", window, cx);
        }
        let selected = self.tasks.data.view.scope == Some(id);
        let key = SharedString::from(format!("task-list-{id}"));
        let item = NavItem::new(key.clone(), NavMark::Dot(solid(list.color)), list.name.clone(), selected);
        let item = item.count(self.tasks.data.list_count(id), false).on_click(cx.listener(move |view, _, _, cx| {
            if !selected {
                view.tasks.data.open_task_list(id);
                cx.notify();
            }
        }));
        with_menu(item, format!("{key}-menu"), RowMenu::List(id), cx)
    }

    /// "Bộ lọc đã lưu".
    fn nav_views(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let name = "Lưu bộ lọc, nhóm, sắp xếp và cột hiện tại";
        let add = IconButton::new("tasks-save-view", lucide::PLUS, name).enabled(!self.tasks.data.loading);
        let add = add.on_click(cx.listener(|view, _, _, cx| view.start_task_name(TaskField::ViewName, None, cx)));
        let head = div().flex().items_center().mt(pt(8.0)).mb(pt(4.0)).child(heading("Bộ lọc đã lưu", cx)).child(add);
        let mut rows = vec![head.into_any_element()];
        if matches!(self.tasks.data.view.view_name, Some((None, _))) {
            rows.push(self.name_box(TaskField::ViewName, "Tên bộ lọc, Enter để lưu", window, cx));
        }
        if self.tasks.data.views.is_empty() && self.tasks.data.view.view_name.is_none() {
            rows.push(hint("Lưu tổ hợp lọc hay dùng để mở lại nhanh.", cx).into_any_element());
        }
        for saved in self.tasks.data.views.clone() {
            let id = saved.id;
            if matches!(self.tasks.data.view.view_name, Some((Some(renamed), _)) if renamed == id) {
                rows.push(self.name_box(TaskField::ViewName, "Tên mới, Enter để lưu", window, cx));
                continue;
            }
            let selected = self.tasks.data.view.active_view == Some(id);
            let key = SharedString::from(format!("task-view-{id}"));
            let mark = NavMark::Icon(lucide::LIST_FILTER);
            let item = NavItem::new(key.clone(), mark, saved.name.clone(), selected);
            let item = item.on_click(cx.listener(move |view, _, _, cx| view.show_saved_view(&saved, cx)));
            rows.push(with_menu(item, format!("{key}-menu"), RowMenu::View(id), cx));
        }
        rows
    }

    fn show_saved_view(&mut self, saved: &TaskView, cx: &mut Context<Self>) {
        let labels = self.labels.as_ref().map(|labels| labels.catalog.as_slice());
        if let Err(told) = self.tasks.data.apply_view(saved, labels) {
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
        }
        cx.notify();
    }

    /// Rows of the menu of list `id`, and how wide they are.
    pub(super) fn list_menu(&self, id: i64, close: &Close, cx: &mut Context<Self>) -> (f32, Vec<MenuRow>) {
        let Some(list) = self.tasks.data.lists.iter().find(|list| list.id == id).cloned() else {
            return (LIST_MENU_WIDTH, Vec::new());
        };
        let enabled = !self.tasks.data.loading;
        let name = list.name.clone();
        let rename = MenuItem::new("list-rename", "Đổi tên").icon(lucide::PENCIL).enabled(enabled);
        let rename = Self::menu_act(rename, close, cx, move |view, cx| {
            view.start_task_name(TaskField::ListName, Some((id, name.clone())), cx);
        });
        let colors = LIST_COLORS.iter().zip(LIST_COLOR_NAMES).enumerate().map(|(at, (color, name))| {
            let color = *color;
            let item = NavItem::new(("list-color", at), NavMark::Dot(solid(color)), name, list.color == color);
            let close = close.clone();
            item.on_click(cx.listener(move |view, _, window, cx| {
                close(window, cx);
                view.change_task_lists(ListOp::ColorList { id, color }, cx);
            }))
            .into_any_element()
        });
        let colors: Vec<AnyElement> = colors.collect();
        let colors = SubMenu { glyph: "", text: "Màu".into(), width: 160.0, rows: colors, on_click: None };
        let archived = !list.archived;
        let text = if archived { "Lưu trữ danh sách" } else { "Bỏ lưu trữ" };
        let archive = MenuItem::new("list-archive", text).icon(lucide::ARCHIVE).enabled(enabled);
        let archive = Self::menu_act(archive, close, cx, move |view, cx| {
            view.change_task_lists(ListOp::ArchiveList { id, archived }, cx);
        });
        let delete = MenuItem::new("list-delete", "Xóa danh sách…").icon(lucide::TRASH_2).danger().enabled(enabled);
        let delete = Self::menu_act(delete, close, cx, move |view, _| view.tasks.data.view.delete_list = Some(id));
        (LIST_MENU_WIDTH, vec![rename, MenuRow::Nested(colors), archive, menu_divider(cx).into(), delete])
    }

    /// The same for the saved filter `id`.
    pub(super) fn view_menu(&self, id: i64, close: &Close, cx: &mut Context<Self>) -> (f32, Vec<MenuRow>) {
        let Some(saved) = self.tasks.data.views.iter().find(|view| view.id == id) else {
            return (VIEW_MENU_WIDTH, Vec::new());
        };
        let (name, renamed) = (saved.name.clone(), saved.name.clone());
        let update = MenuItem::new("view-update", "Cập nhật theo bộ lọc hiện tại").icon(lucide::REFRESH);
        let update = Self::menu_act(update, close, cx, move |view, cx| {
            let payload = view.tasks.data.view.payload();
            view.change_task_lists(ListOp::SaveView { name: name.clone(), payload }, cx);
        });
        let rename = MenuItem::new("view-rename", "Đổi tên").icon(lucide::PENCIL);
        let rename = Self::menu_act(rename, close, cx, move |view, cx| {
            view.start_task_name(TaskField::ViewName, Some((id, renamed.clone())), cx);
        });
        let delete = MenuItem::new("view-delete", "Xóa bộ lọc").icon(lucide::TRASH_2).danger();
        let delete = Self::menu_act(delete, close, cx, move |view, cx| {
            view.change_task_lists(ListOp::DeleteView { id }, cx);
        });
        (VIEW_MENU_WIDTH, vec![update, rename, delete])
    }

    /// Row of the right-click menu that closes it and does `act`.
    pub(super) fn menu_act(
        item: MenuItem,
        close: &Close,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> MenuRow {
        let close = close.clone();
        let click = cx.weak_entity();
        item.on_click(move |_, window, cx| {
            close(window, cx);
            let _ = click.update(cx, |view, cx| {
                act(view, cx);
                cx.notify();
            });
        })
        .into()
    }
}

/// A name people wrote, on one line.
pub(super) fn one_line(text: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(written(text))
}
