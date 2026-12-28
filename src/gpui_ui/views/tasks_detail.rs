//! The detail pane of a task: its form, checklist, files, subtasks and comments.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, SharedString, Styled, Subscription, Window,
};
use gpui_component::input::Paste;

use super::note_blocks::{NoteBlocks, NoteBlocksEvent};
use super::notes_editor::PaneLayer;
use super::source_card::source_card;
use super::tasks_fields::TaskField;
use super::tasks_files::copied_text;
use super::tasks_nav::one_line;
use super::tasks_page::{busy_line, caption, card_line, label_text, now_ms, scrolled, SIGNED_OUT};
use super::tasks_row::{copy_task_text, round_check, title_ink, tone_ink};
use super::tasks_toolbar::{checked, chip_with_card};
use super::workspace::{Columns, Workspace, WorkspaceEvent};
use crate::app_core::model::task_detail::{after_choices, store_blocks, task_from_message, EventsTab};
use crate::app_core::model::task_quick::{QuickLine, TaskPlace};
use crate::app_core::model::task_rows::{completion_job, subtask_progress};
use crate::app_core::model::tasks::{PaneInput, Tasks};
use crate::chat::ChatMessage;
use crate::gpui_ui::components::button::{Button, IconButton, TextButton};
use crate::gpui_ui::components::chip::Chip;
use crate::gpui_ui::components::date_editor::DateEditor;
use crate::gpui_ui::components::detail_pane::{content_width, DetailPane, PaneAction};
use crate::gpui_ui::components::dialog::{Dialog, DialogChoice};
use crate::gpui_ui::components::menu::{MenuItem, NavItem, NavMark};
use crate::gpui_ui::components::notice::{progress_bar, section_header, Notice, Tone};
use crate::gpui_ui::components::paint::{spinner, SPINNER};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, solid};
use crate::note_blocks::{from_markdown, NoteBlock};
use crate::personal_tasks::{PersonalTask, TaskKind, TaskRepeat, TaskState};
use crate::task_editor::TaskEditor;
use crate::task_lists::{TaskEventKind, MAX_DEPENDENCIES};
use crate::task_work::{task_as_text, TaskJob};
use crate::ui_core::detail_pane::{PanePlace, PaneSize};
use crate::ui_core::hover_bar::Area;
use crate::ui_core::lucide;
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::preview;
use crate::ui_core::task_board::deadline_group;
use crate::ui_core::task_props::{self, kind_name, Prop};
use crate::ui_core::task_words::when_text;
use crate::ui_core::type_scale::TextRole;

const SIZE: PaneSize = PaneSize { width: 760.0, max_content: 1100.0 };
/// Width from which what can be added has a column of its own.
const WIDE: f32 = 680.0;
const SIDE_WIDTH: f32 = 200.0;
/// How far the task stands off an open note over another page.
const AWAY_STEP: f32 = 36.0;
/// The small bar of a task stands this much above the one of a note.
const BAR_STEP: f32 = 40.0;
const MORE_KEY: &str = "task-more";

/// The date editor of the open popover: which field it changes, and what tells of a change.
pub(super) struct DateSlot {
    pub is_start: bool,
    pub editor: Entity<DateEditor>,
    pub _picked: Subscription,
}

impl Workspace {
    /// The open task.
    pub(super) fn open_editor(&self) -> Option<&TaskEditor> {
        self.tasks.data.detail.editor.as_ref()
    }

    /// Change the open task, unless a save of it waits for its answer.
    pub(super) fn edit_task(&mut self, change: impl FnOnce(&mut TaskEditor), cx: &mut Context<Self>) {
        if let Some(editor) = self.tasks.data.detail.editor.as_mut().filter(|editor| editor.operation.is_none()) {
            change(editor);
        }
        cx.notify();
    }

    /// The detail pane and how it is drawn; `None` while no task is open.
    pub(super) fn render_task_pane(
        &mut self,
        columns: Columns,
        (screen, page): ((f32, f32), Area),
        note: &PaneLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(PanePlace, AnyElement)> {
        let editor = self.open_editor()?;
        let glyph = match editor.task.content.kind {
            TaskKind::Appointment => lucide::CALENDAR,
            TaskKind::Work => lucide::SQUARE_CHECK,
        };
        let title = task_props::pane_title(editor);
        self.tasks.fields.show_pane(self.tasks.data.detail.nonce);
        let on_page = self.page() == Page::Tasks;
        let memory = if on_page { self.tasks.pane.clone() } else { self.tasks.away.clone() };
        let mut state = memory.read(cx).state;
        if !on_page {
            state.pinned &= self.in_chat() && note.taken() == 0.0;
            state = state.beside(page, self.list_beside(columns), SIZE, if note.floats() { AWAY_STEP } else { 0.0 });
        }
        let place = state.place(screen, page, SIZE);
        self.tasks.pane_shown = place != PanePlace::Bar;
        let contents =
            if self.tasks.pane_shown { self.pane_contents(content_width(place, SIZE), window, cx) } else { div() };
        let contents = contents.when(!on_page, |contents| contents.track_focus(&self.tasks.away_focus));
        let grown = memory.clone();
        let action = (place == PanePlace::Column).then(|| PaneAction {
            glyph: lucide::MAXIMIZE_2,
            name: "Mở rộng",
            run: Self::on_click(cx, move |_, _, cx| {
                grown.update(cx, |pane, cx| {
                    pane.state.expand();
                    cx.notify();
                });
            }),
        });
        let close =
            cx.listener(|view, _, _, cx| view.use_task_pane(PaneInput { close: true, ..PaneInput::default() }, cx));
        let rise = self.bar_rise() + if note.is_bar() { BAR_STEP } else { 0.0 };
        let pane = DetailPane::new("task-pane", &memory, (glyph, title), (place, page, SIZE), contents, close)
            .floor(&self.floor)
            .bar_off(note.taken() + columns.gap, rise + columns.gap)
            .on_press(Self::brings_forward(true, cx));
        Some((place, pane.action(action).into_any_element()))
    }

    fn pane_contents(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(editor) = self.open_editor() else { return div() };
        let pal = palette(cx);
        let context = caption(task_props::pane_context(editor, now_ms()), cx);
        let form_error = editor.error.clone();
        let stuck = editor.operation.is_some() && !self.tasks.data.loading;
        let editable = editor.operation.is_none() && !self.tasks.data.loading;
        let head = self.pane_head(window, cx);
        let busy = self.pane_busy(cx);
        let files = &self.tasks.data.files;
        let previews = (!files.preview_error.is_empty()).then(|| {
            let again = Button::secondary("task-previews-again", "Tải lại ảnh xem trước");
            Notice::new("task-previews-error", Tone::Danger, files.preview_error.clone()).action(again.on_click(
                cx.listener(|view, _, _, cx| {
                    view.tasks.data.files.retry_previews();
                    cx.notify();
                }),
            ))
        });
        let failed =
            (!files.error.is_empty()).then(|| Notice::new("task-files-error", Tone::Danger, files.error.clone()));
        let refused = (!form_error.is_empty()).then(|| Notice::new("task-form-error", Tone::Danger, form_error));
        self.request_task_previews();
        let wide = width >= WIDE;
        let room = width - crate::gpui_ui::scrolling::BAR_ROOM;
        let main_width = if wide { room - SIDE_WIDTH - 16.0 } else { room };
        let main = self.pane_main(main_width, wide, window, cx).w(pt(main_width));
        let side = wide.then(|| self.adds_column(window, cx).flex_none().w(pt(SIDE_WIDTH)));
        // While a save has no answer the form waits. The pointer is kept off it, not the keys: a
        // short save must not swallow what is being typed.
        let body = div()
            .relative()
            .flex()
            .justify_between()
            .when(stuck, |el| el.opacity(0.5))
            .child(main)
            .children(side)
            .when(!editable, |el| el.child(div().absolute().inset_0().occlude()));
        let handle = self.tasks.pane_scroll.clone();
        let dropped = cx.listener(|view, paths: &gpui::ExternalPaths, _, cx| {
            view.add_task_files(paths.paths().to_vec(), cx);
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(pt(8.0))
            .on_drop(dropped)
            .capture_action(cx.listener(|view, _: &Paste, _, cx| {
                if view.paste_into_task(cx) {
                    cx.stop_propagation();
                }
            }))
            .child(head)
            .child(context)
            .children(busy)
            .children(previews)
            .children(failed)
            .children(refused)
            .child(scrolled("task-pane-form", &handle, body, window, cx))
            .child(div().flex_none().h(pt(1.0)).bg(pal.border))
            .child(self.pane_foot(cx))
    }

    /// The kind of the task, its source and "⋯".
    fn pane_head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(editor) = self.open_editor() else { return div() };
        let kind = editor.task.content.kind;
        let source = editor.task.content.source.clone();
        let page = cx.weak_entity();
        let kinds = [(TaskKind::Work, "Công việc"), (TaskKind::Appointment, "Lịch hẹn")];
        let kinds = Segmented::new("task-kind", kind, kinds, move |kind, _, cx| {
            let _ = page.update(cx, |view, cx| view.edit_task(|editor| editor.task.content.kind = kind, cx));
        });
        let open = source.map(|source| {
            IconButton::new("task-open-source", lucide::EXTERNAL_LINK, "Mở tin gốc")
                .on_click(cx.listener(move |view, _, _, cx| view.show_pane_source(&source, cx)))
        });
        let more = IconButton::new(MORE_KEY, lucide::ELLIPSIS, "Thêm thao tác").active(self.tasks.card.is(MORE_KEY));
        let more = more.on_click({
            let toggle = Self::task_card_toggle(MORE_KEY, cx);
            move |event, window, cx| toggle(event, window, cx)
        });
        let more = self.with_task_card(MORE_KEY, more, 220.0, Self::more_rows, window, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(2.0))
            .child(kinds)
            .child(div().flex_1())
            .children(open)
            .child(more)
    }

    /// Make a task or an appointment of a message, to be saved in the pane.
    pub fn make_task_of(&mut self, message: &ChatMessage, kind: TaskKind, cx: &mut Context<Self>) {
        let Some(thread) = self.data.selected().map(|thread| thread.id.clone()) else { return };
        if !self.tasks_ready() {
            return cx.emit(WorkspaceEvent::Told(SIGNED_OUT.to_owned()));
        }
        if !self.may_leave_task(false, cx) {
            return;
        }
        match task_from_message(&self.account.uin, &thread, message, kind, &self.data.threads) {
            Ok(task) => self.show_task_editor(TaskEditor::new_import(task), cx),
            Err(error) => cx.emit(WorkspaceEvent::Told(error.to_string())),
        }
    }

    /// Go to the message the open task is about. The task stays open over the conversation.
    pub(super) fn show_pane_source(&mut self, source: &crate::personal_notes::MessageSource, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        self.open_task_source(source, cx);
    }

    /// Rows of "⋯".
    fn more_rows(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(editor) = self.open_editor() else { return Vec::new() };
        let editable = editor.operation.is_none() && !self.tasks.data.loading;
        let content = &editor.task.content;
        let once = content.repeat == TaskRepeat::Once;
        let saved = editor.task.id.is_some();
        let mut rows = Vec::new();
        if let Some(source) = content.source.clone() {
            let open = MenuItem::new("more-source", "Mở tin gốc").icon(lucide::EXTERNAL_LINK);
            rows.push(Self::card_row(open, cx, move |view, cx| view.show_pane_source(&source, cx)));
            let unlink = MenuItem::new("more-unlink", "Gỡ liên kết tin gốc").icon(lucide::UNLINK).enabled(editable);
            rows.push(Self::card_row(unlink, cx, |view, cx| {
                view.edit_task(
                    |editor| {
                        editor.task.content.source = None;
                        editor.task.content.source_quote = None;
                    },
                    cx,
                );
            }));
            rows.push(card_line(cx));
        }
        let copy = MenuItem::new("more-copy", "Nhân bản công việc").icon(lucide::PLUS).shortcut("Ctrl+D");
        rows.push(Self::card_row(copy.enabled(editable && saved), cx, Self::duplicate_open_task));
        let text = MenuItem::new("more-text", "Sao chép nội dung").icon(lucide::COPY);
        rows.push(Self::card_row(text, cx, |view, cx| {
            view.take_marked_tasks(cx);
            if let Some(editor) = view.open_editor() {
                copy_task_text(task_as_text(&editor.task), cx);
            }
        }));
        rows.push(card_line(cx));
        let set = |state: TaskState| {
            move |view: &mut Self, cx: &mut Context<Self>| {
                view.edit_task(|editor| editor.task.content.state = state, cx);
            }
        };
        rows.push(if content.state == TaskState::Cancelled {
            let back = MenuItem::new("more-back", "Bỏ đánh dấu đã hủy").icon(lucide::CIRCLE_DOT).enabled(editable);
            Self::card_row(back, cx, set(TaskState::Todo))
        } else {
            let cancel = MenuItem::new("more-cancel", "Đánh dấu đã hủy").icon(lucide::BAN).danger();
            Self::card_row(cancel.enabled(editable && once), cx, set(TaskState::Cancelled))
        });
        let delete = MenuItem::new("more-delete", "Xóa công việc…").icon(lucide::TRASH_2).danger();
        rows.push(Self::card_row(delete.enabled(editable && saved), cx, |view, cx| {
            if let Some(task) = view.open_editor().map(|editor| editor.task.clone()) {
                view.ask_to_delete_tasks(&[&task], cx);
            }
        }));
        rows
    }

    /// An unsaved copy of the open task takes its place.
    pub(super) fn duplicate_open_task(&mut self, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        let Some(copy) = self.open_editor().map(Tasks::duplicate) else { return };
        match copy {
            Ok(copy) => self.open_task_copy(copy, cx),
            Err(told) => cx.emit(WorkspaceEvent::Told(told.to_owned())),
        }
    }

    /// What is on its way for the files.
    fn pane_busy(&self, cx: &App) -> Vec<Div> {
        let files = &self.tasks.data.files;
        let lines = [
            (self.tasks.data.is_picking(&self.account.uin), "task-picking", "Đang chọn hoặc sao chép tệp…"),
            (files.previews_loading, "task-previews", "Đang tải ảnh xem trước…"),
            (files.file_loading.is_some(), "task-file", "Đang mở tệp…"),
            (files.image_loading.is_some(), "task-image", "Đang mở ảnh…"),
        ];
        lines.into_iter().filter(|(on, ..)| *on).map(|(_, id, text)| busy_line(id, text, cx)).collect()
    }

    fn pane_foot(&self, cx: &Context<Self>) -> Div {
        let Some(editor) = self.open_editor() else { return div() };
        let loading = self.tasks.data.loading;
        let status = caption(task_props::pane_status(editor, loading), cx).flex_1().min_w_0().truncate();
        let turning = loading.then(|| spinner("task-saving", SPINNER, palette(cx).text_secondary));
        let close = Button::secondary("task-close", "Hủy").on_click(cx.listener(|view, _, _, cx| {
            view.use_task_pane(PaneInput { close: true, ..PaneInput::default() }, cx);
        }));
        let ready = !loading && !self.tasks.data.is_picking(&self.account.uin);
        let save = Button::primary("task-save", task_props::save_label(editor)).hint("Ctrl+S").enabled(ready);
        let save = save.on_click(cx.listener(|view, _, _, cx| {
            view.use_task_pane(PaneInput { save: true, ..PaneInput::default() }, cx);
        }));
        div().flex().flex_none().items_center().gap(pt(8.0)).children(turning).child(status).child(close).child(save)
    }

    /// The form itself.
    fn pane_main(&mut self, width: f32, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(editor) = self.open_editor() else { return div() };
        let appointment = editor.task.content.kind == TaskKind::Appointment;
        let catalog = self.label_catalog();
        let gone: Vec<i64> =
            editor.task.label_ids.iter().copied().filter(|id| !catalog.iter().any(|label| label.id == *id)).collect();
        let gone = (!gone.is_empty() && self.labels.is_some()).then(|| {
            let remove = Button::secondary("task-labels-gone", "Gỡ nhãn không còn tồn tại").on_click(cx.listener(
                move |view, _, _, cx| {
                    let gone = gone.clone();
                    view.edit_task(|editor| editor.task.label_ids.retain(|id| !gone.contains(id)), cx);
                },
            ));
            let told = "Một số nhãn không còn trong danh sách.";
            Notice::new("task-labels-notice", Tone::Warning, told).action(remove)
        });
        let title = self.pane_title_row(window, cx);
        let tiles = self.property_tiles(width, window, cx);
        let adds = (!wide).then(|| self.inline_adds(window, cx)).flatten();
        let place = self.pane_place(window, cx);
        let after = self.pane_after(window, cx);
        let description = self.pane_description(appointment, window, cx);
        let checklist = self.pane_checklist(window, cx);
        let files = self.pane_files(width, window, cx);
        let source = self.pane_source(cx);
        let subtasks = self.pane_subtasks(window, cx);
        let events = self.pane_events(window, cx);
        div()
            .flex()
            .flex_col()
            .gap(pt(8.0))
            .child(title)
            .child(tiles)
            .children(adds)
            .children(gone)
            .children(place)
            .child(after)
            .child(description)
            .children(checklist)
            .children(files)
            .children(source)
            .children(subtasks)
            .children(events)
    }

    fn pane_title_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(editor) = self.open_editor() else { return div() };
        let content = &editor.task.content;
        let kind = kind_name(content.kind).to_lowercase();
        let once = content.repeat == TaskRepeat::Once;
        let done = Self::is_done(content.state);
        let turn = Self::on_click(cx, move |view, _, cx| {
            let state = if done { TaskState::Todo } else { TaskState::Completed };
            view.edit_task(|editor| editor.task.content.state = state, cx);
        });
        let hint = (!once).then(|| "Mục lặp: hoàn thành từng kỳ trong danh sách hoặc lịch.".into());
        let check = round_check("task-pane-done", format!("Hoàn thành {kind}"), (done, once), hint, turn, window, cx);
        let name = format!("Tiêu đề {kind}");
        let title = self.task_plain(TaskField::Title, "Tiêu đề (bắt buộc)", name, TextRole::Title, window, cx);
        div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .child(div().size(pt(18.0)).flex_none().child(check))
            .child(div().flex().flex_1().min_w_0().strong().child(title))
    }

    /// Which task list and section the task is in. A subtask names its parent instead.
    fn pane_place(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let content = &self.open_editor()?.task.content;
        let row = div().flex().flex_wrap().items_center().gap(pt(8.0));
        if let Some(parent) = content.parent_id {
            let title = self.tasks.data.tasks.iter().find(|task| task.id == Some(parent));
            let title =
                title.map_or_else(|| "việc cha".to_owned(), |task| format!("“{}”", preview(&task.content.title, 50)));
            let open = Self::on_click(cx, move |view, _, cx| view.open_from_detail(parent, cx));
            let ink = palette(cx).primary_text;
            let link = Press::new("task-parent", title.clone()).tooltip(Some("Mở việc cha".into()));
            let link = link.on_click(Some(open)).render(window, cx);
            let link = link.role_text(TextRole::Label).text_color(ink).child(written(title));
            let told = caption("· cùng danh sách với việc cha", cx);
            return Some(row.child(label_text("Việc con của", cx)).child(link).child(told));
        }
        let (list, section) = (content.list_id, content.section_id);
        let lists: Vec<_> =
            self.tasks.data.lists.iter().filter(|other| !other.archived || list == Some(other.id)).cloned().collect();
        if lists.is_empty() && list.is_none() {
            return None;
        }
        let named = list.and_then(|id| lists.iter().find(|other| other.id == id));
        let named = named.map_or("Việc của tôi", |list| list.name.as_str());
        let chip = chip_with_card("task-list", named, 0, cx);
        let rows = move |_: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let put = |id: Option<i64>| {
                cx.listener(move |view: &mut Self, _: &gpui::ClickEvent, window, cx| {
                    view.close_task_card(window, cx);
                    view.edit_task(
                        |editor| {
                            let content = &mut editor.task.content;
                            if content.list_id != id {
                                content.section_id = None;
                            }
                            content.list_id = id;
                        },
                        cx,
                    );
                })
            };
            let mark = NavMark::Icon(lucide::LIST_CHECKS);
            let none = NavItem::new("task-list-none", mark, "Không thuộc danh sách", list.is_none());
            let mut rows = vec![none.on_click(put(None)).into_any_element()];
            rows.extend(lists.iter().map(|other| {
                let mark = NavMark::Dot(solid(other.color));
                let id = ("task-list-row", other.id as u64);
                let item = NavItem::new(id, mark, other.name.clone(), list == Some(other.id));
                item.on_click(put(Some(other.id))).into_any_element()
            }));
            rows
        };
        let chip = self.with_task_card("task-list", chip, 220.0, rows, window, cx);
        let mut row = row.child(label_text("Danh sách", cx)).child(chip);
        let sections: Vec<_> =
            self.tasks.data.sections.iter().filter(|other| Some(other.list_id) == list).cloned().collect();
        if !sections.is_empty() {
            let named = section.and_then(|id| sections.iter().find(|other| other.id == id));
            let named = named.map_or("Chưa xếp mục", |section| section.name.as_str());
            let chip = chip_with_card("task-section", named, 0, cx);
            let rows = move |_: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                let put = |item: MenuItem, id: Option<i64>| {
                    Self::card_row(item, cx, move |view, cx| {
                        view.edit_task(|editor| editor.task.content.section_id = id, cx);
                    })
                };
                let mut rows = vec![put(checked(("task-section-row", 0), "Chưa xếp mục", section.is_none()), None)];
                rows.extend(sections.iter().enumerate().map(|(at, other)| {
                    let on = section == Some(other.id);
                    put(checked(("task-section-row", at + 1), other.name.clone(), on), Some(other.id))
                }));
                rows
            };
            let chip = self.with_task_card("task-section", chip, 200.0, rows, window, cx);
            row = row.child(label_text("Mục", cx)).child(chip);
        }
        Some(row)
    }

    /// "Sau việc": what the task waits for.
    fn pane_after(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().flex_wrap().items_center().gap(pt(6.0)).child(label_text("Sau việc", cx));
        let Some(editor) = self.open_editor() else { return row };
        let (own, after) = (editor.task.id, editor.task.content.after.clone());
        for id in &after {
            let id = *id;
            let (name, done) = self.tasks.data.waited_for(id);
            let label = if done { format!("{name} ✓") } else { name };
            let chip = Chip::new(("task-after", id as u64), label, true).trailing(lucide::X);
            row = row.child(chip.on_click(cx.listener(move |view, _, _, cx| {
                view.edit_task(|editor| editor.task.content.after.retain(|other| *other != id), cx);
            })));
        }
        if after.len() >= MAX_DEPENDENCIES {
            return row;
        }
        let label = if after.is_empty() { "+ Chờ việc khác xong" } else { "+ Thêm" };
        let chip = chip_with_card("task-after-add", label, 0, cx);
        let rows = move |view: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let search = view.task_box(TaskField::AfterQuery, "Tìm công việc", "Tìm công việc để chờ", window, cx);
            let mut rows = vec![div().w(pt(280.0)).child(search).into_any_element()];
            let data = &view.tasks.data;
            let choices = after_choices(own, &after, &data.detail.after_query, &data.tasks);
            if choices.is_empty() {
                rows.push(caption("Không có công việc phù hợp.", cx).into_any_element());
            }
            rows.extend(choices.into_iter().enumerate().map(|(at, task)| {
                let id = task.id;
                let item = MenuItem::new(("task-after-row", at), preview(&task.content.title, 40));
                Self::card_row(item.icon(lucide::SQUARE_CHECK), cx, move |view, cx| {
                    view.edit_task(|editor| editor.task.content.after.extend(id), cx);
                    view.tasks.data.detail.after_query.clear();
                })
            }));
            rows
        };
        row.child(self.with_task_card("task-after-add", chip, 280.0, rows, window, cx))
    }

    /// "Mô tả" in the block editor, made anew for every opening of the pane.
    fn pane_description(&mut self, appointment: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let nonce = self.tasks.data.detail.nonce;
        let text = self.open_editor().map(|editor| editor.task.content.description.clone()).unwrap_or_default();
        let blocks = match &self.tasks.description {
            Some((made, blocks, _)) if *made == nonce => blocks.clone(),
            _ => {
                let scroll = self.tasks.pane_scroll.clone();
                let blocks = cx.new(|_| NoteBlocks::new(from_markdown(&text), scroll));
                let told = cx.subscribe_in(&blocks, window, |view, blocks, event, window, cx| match event {
                    NoteBlocksEvent::Changed => {
                        let blocks = blocks.read(cx).blocks().to_vec();
                        view.description_typed(&blocks, cx);
                    }
                    NoteBlocksEvent::OpenLink(url) => view.open_note_link(url, cx),
                    NoteBlocksEvent::PasteFiles => {
                        if view.paste_into_task(cx) {
                            return;
                        }
                        if let Some(text) = copied_text(cx) {
                            blocks.update(cx, |blocks, cx| blocks.insert_text(&text, window, cx));
                        }
                    }
                    NoteBlocksEvent::OpenSource(source) => view.show_pane_source(source, cx),
                    NoteBlocksEvent::OpenImage(_) => {}
                });
                self.tasks.description = Some((nonce, blocks.clone(), told));
                blocks
            }
        };
        let hint = if appointment { "Thêm ghi chú cho lịch hẹn" } else { "Thêm ghi chú cho công việc" };
        let hint = text.is_empty().then(|| caption(hint, cx));
        let title = section_header("Mô tả", None, false, cx);
        div().flex().flex_col().gap(pt(8.0)).pt(pt(4.0)).child(title).children(hint).child(blocks)
    }

    /// The block editor of the description, for tests.
    pub fn description_blocks(&self) -> Option<&Entity<NoteBlocks>> {
        self.tasks.description.as_ref().map(|(_, blocks, _)| blocks)
    }

    fn description_typed(&mut self, blocks: &[NoteBlock], cx: &mut Context<Self>) {
        if let Some(editor) = self.tasks.data.detail.editor.as_mut() {
            store_blocks(blocks, &mut editor.task.content.description);
        }
        cx.notify();
    }

    /// Take the word an input method is still putting together in the description.
    pub(super) fn take_marked_description(&mut self, cx: &mut Context<Self>) {
        let nonce = self.tasks.data.detail.nonce;
        let Some((made, blocks, _)) = &self.tasks.description else { return };
        if *made != nonce {
            return;
        }
        let before = blocks.read(cx).blocks().to_vec();
        let blocks = blocks.update(cx, |blocks, cx| blocks.take_blocks(cx));
        if blocks != before {
            self.description_typed(&blocks, cx);
        }
    }

    /// Checklist with its progress; Enter in a line adds one below.
    fn pane_checklist(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let editor = self.open_editor()?;
        let items = editor.task.content.checklist.clone();
        if items.is_empty() {
            return None;
        }
        let pal = palette(cx);
        let progress = editor.task.progress();
        let hide = self.tasks.data.detail.hide_done;
        let any_done = progress.is_some_and(|(done, _)| done > 0);
        let text = if hide { "Hiện mục đã xong" } else { "Ẩn mục đã xong" };
        let turn = TextButton::new("checklist-hide", None, text).enabled(hide || any_done);
        let turn = turn.on_click(cx.listener(move |view, _, _, cx| {
            view.tasks.data.detail.hide_done = !hide;
            cx.notify();
        }));
        let count = progress.map(|(done, total)| caption(format!("{done}/{total}"), cx));
        let head = div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .child(section_header("Checklist", None, false, cx))
            .children(count)
            .child(div().flex_1())
            .child(turn);
        let bar = progress.map(|(done, total)| progress_bar(done, total, cx));
        let focus = self.tasks.data.detail.focus_check;
        let mut lines = div().flex().flex_col().gap(pt(2.0)).when(progress.is_some(), |el| el.mt(pt(-8.0)));
        for (at, item) in items.iter().enumerate() {
            if hide && item.checked && focus != Some(at) {
                continue;
            }
            let field = TaskField::Check(at);
            let turn = Self::on_click(cx, move |view, _, cx| {
                view.edit_task(
                    |editor| {
                        if let Some(item) = editor.task.content.checklist.get_mut(at) {
                            item.checked = !item.checked;
                        }
                    },
                    cx,
                );
            });
            let check = round_check(("check", at), "Xong mục checklist", (item.checked, true), None, turn, window, cx);
            let line = self.task_plain(field, "Việc cần làm", "Nội dung checklist", TextRole::Body, window, cx);
            let struck = item.checked && !self.is_task_field_focused(field, window, cx);
            let strike = struck
                .then(|| div().absolute().left_0().right_0().top(gpui::relative(0.5)).h(pt(1.0)).bg(pal.text_muted));
            let remove = IconButton::new(("check-remove", at), lucide::X, "Gỡ mục checklist");
            let remove = remove.on_click(cx.listener(move |view, _, _, cx| {
                view.take_marked_tasks(cx);
                view.tasks.fields.forget_checks();
                view.edit_task(
                    |editor| {
                        if at < editor.task.content.checklist.len() {
                            editor.task.content.checklist.remove(at);
                        }
                    },
                    cx,
                );
            }));
            let line = div().relative().flex().flex_1().min_w_0().child(line).children(strike);
            let check = div().flex_none().size(pt(18.0)).child(check);
            lines = lines.child(div().flex().items_center().gap(pt(8.0)).child(check).child(line).child(remove));
        }
        let list = div().flex().flex_col().gap(pt(8.0)).child(head).children(bar).child(lines);
        let add = TextButton::new("check-add", Some(lucide::PLUS), "Thêm mục · Enter thêm dòng tiếp");
        let add = add.on_click(cx.listener(|view, _, _, cx| view.add_check_line(cx)));
        Some(list.child(div().flex().child(add)))
    }

    /// Start a new line at the end of the checklist.
    pub(super) fn add_check_line(&mut self, cx: &mut Context<Self>) {
        let detail = &mut self.tasks.data.detail;
        if let Some(mut editor) = detail.editor.take() {
            if editor.operation.is_none() {
                detail.add_check(&mut editor.task.content.checklist, None);
            }
            detail.editor = Some(editor);
        }
        cx.notify();
    }

    /// "Tin gốc": the message the task was made from.
    fn pane_source(&self, cx: &mut Context<Self>) -> Option<Div> {
        let content = &self.open_editor()?.task.content;
        let source = content.source.clone()?;
        let asked = source.clone();
        let open = cx.listener(move |view, _: &ClickEvent, _, cx| view.show_pane_source(&asked, cx));
        let card = source_card(&self.data.threads, &source, content.source_quote.as_deref(), open, cx);
        let title = section_header("Tin gốc", None, false, cx);
        Some(div().flex().flex_col().gap(pt(8.0)).child(title).child(card))
    }

    /// Show task `id` in place of the open one, unless that has unsaved changes.
    fn open_from_detail(&mut self, id: i64, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        let uin = self.account.uin.clone();
        match self.tasks.data.leave_for_other(&uin) {
            Ok(()) => {
                self.drop_task_pictures();
                self.tasks.opens_away = self.page() != Page::Tasks;
                self.send_task_job(TaskJob::Open { id }, cx);
            }
            Err(reason) => cx.emit(WorkspaceEvent::Told(reason.to_owned())),
        }
    }

    /// "Việc con": progress, the subtasks and the box that adds one.
    fn pane_subtasks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let editor = self.open_editor()?;
        if editor.task.content.parent_id.is_some() {
            return None;
        }
        let Some(id) = editor.task.id else {
            return Some(caption("Lưu công việc để thêm việc con và bình luận.", cx));
        };
        let data = &self.tasks.data;
        let kids: Vec<PersonalTask> =
            data.tasks.iter().filter(|task| task.content.parent_id == Some(id)).cloned().collect();
        let progress = subtask_progress(&data.tasks, id);
        let mut list = div().flex().flex_col().gap(pt(8.0)).pt(pt(4.0)).child(section_header(
            "Việc con",
            progress.map(|(_, total)| total),
            false,
            cx,
        ));
        if let Some((done, total)) = progress {
            let bar = div().flex_1().child(progress_bar(done, total, cx));
            let count = caption(format!("{done}/{total}"), cx);
            list = list.child(div().flex().items_center().gap(pt(8.0)).child(count).child(bar));
        }
        let mut rows = div().flex().flex_col().gap(pt(4.0));
        for kid in &kids {
            rows = rows.child(self.subtask_row(kid, window, cx));
        }
        let add =
            self.task_box(TaskField::Subtask, "+ Thêm việc con… vd: Gửi bản nháp mai 9h", "Thêm việc con", window, cx);
        Some(list.child(rows.child(add)))
    }

    fn subtask_row(&self, kid: &PersonalTask, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let id = kid.id.unwrap_or_default();
        let content = &kid.content;
        let (title, done, closed) =
            (preview(&content.title, 80), Self::is_done(content.state), content.state.terminal());
        let once = content.repeat == TaskRepeat::Once;
        let enabled = !self.tasks.data.loading && content.state != TaskState::Cancelled && once;
        let job = completion_job(kid, None, !done);
        let turn = Self::on_click(cx, move |view, _, cx| {
            if let Some(job) = job.clone() {
                view.send_task_job_or_say_busy(job, cx);
            }
        });
        let name = format!("Hoàn thành việc con: {title}");
        let check = round_check(("subtask-done", id as u64), name, (done, enabled), None, turn, window, cx);
        let open = Self::on_click(cx, move |view, _, cx| view.open_from_detail(id, cx));
        let link = Press::new(("subtask", id as u64), title.clone()).tooltip(Some("Mở việc con".into()));
        let link = link.on_click(Some(open)).render(window, cx).flex_1().min_w_0();
        let link = link.child(title_ink(one_line(title).role_text(TextRole::Body), closed, &pal));
        let party = kid.related.first().map(|party| {
            div()
                .flex_none()
                .role_text(TextRole::Caption)
                .text_color(pal.text_secondary)
                .child(written(preview(&party.display_name, 18)))
        });
        let deadline = deadline_group(kid, now_ms(), &chrono::Local);
        let time = when_text(kid, deadline, closed, chrono::Local::now().naive_local()).map(|(time, tone)| {
            div().flex_none().role_text(TextRole::Caption).text_color(tone_ink(&pal, tone.into())).child(time)
        });
        let check = div().flex_none().size(pt(18.0)).child(check);
        div().flex().items_center().gap(pt(8.0)).child(check).child(link).children(party).children(time)
    }

    pub(super) fn submit_subtask(&mut self, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        let text = self.tasks.data.quick.subtask_text.trim().to_owned();
        let Some(parent) = self.tasks.data.detail.open_id().filter(|_| !text.is_empty()) else { return };
        let place = TaskPlace { parent: Some(parent), ..TaskPlace::default() };
        let line = QuickLine { text, read_when: true, place, ..QuickLine::default() };
        if let Err(error) = self.save_quick_task(&line, cx) {
            cx.emit(WorkspaceEvent::Told(error));
        }
    }

    pub(super) fn submit_comment(&mut self, cx: &mut Context<Self>) {
        self.take_marked_tasks(cx);
        let text = self.tasks.data.detail.comment_text.trim().to_owned();
        let Some(id) = self.tasks.data.detail.open_id().filter(|_| !text.is_empty()) else { return };
        self.send_task_job_or_say_busy(TaskJob::Comment { id, text }, cx);
    }

    /// "Bình luận" and "Hoạt động".
    fn pane_events(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.tasks.data.detail.open_id()?;
        let tab = self.tasks.data.detail.events_tab;
        let page = cx.weak_entity();
        let tabs = Segmented::new("task-events", tab, EventsTab::ALL, move |tab, _, cx| {
            let _ = page.update(cx, |view, cx| {
                view.tasks.data.detail.events_tab = tab;
                cx.notify();
            });
        });
        let list = div().flex().flex_col().gap(pt(8.0)).pt(pt(6.0)).child(div().flex().child(tabs));
        let pal = palette(cx);
        let Some(events) = self.tasks.data.detail.shown_events(id) else {
            let turning = spinner("task-events-busy", SPINNER, pal.text_secondary);
            return Some(
                list.child(div().flex().items_center().gap(pt(8.0)).child(turning).child(caption("Đang tải…", cx))),
            );
        };
        let comments = tab.kind() == TaskEventKind::Comment;
        let none = if comments { "Chưa có bình luận." } else { "Chưa có hoạt động." };
        let none = events.is_empty().then(|| caption(none, cx));
        let enabled = !self.tasks.data.loading;
        let rows = events.into_iter().map(|event| {
            let when = chrono::DateTime::from_timestamp_millis(event.at_ms)
                .map(|time| time.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
                .unwrap_or_default();
            let text = div().role_text(TextRole::Body).text_color(pal.text_primary).child(written(event.body));
            let about = div().flex().flex_col().flex_1().min_w_0().gap(pt(2.0)).child(caption(when, cx)).child(text);
            let event = event.id;
            let remove = comments.then(|| {
                let remove = IconButton::new(("comment-remove", event as u64), lucide::X, "Xóa bình luận");
                remove.enabled(enabled).on_click(cx.listener(move |view, _, _, cx| {
                    view.send_task_job_or_say_busy(TaskJob::DeleteComment { id, event }, cx);
                }))
            });
            div().flex().gap(pt(4.0)).child(about).children(remove)
        });
        let list = list.children(none).children(rows.collect::<Vec<_>>());
        if !comments {
            return Some(list);
        }
        let hint = "Viết bình luận — chỉ lưu trên máy";
        let field = self.task_area(TaskField::Comment, hint, "Viết bình luận", (2, 8), window, cx);
        let ready = enabled && !self.tasks.data.detail.comment_text.trim().is_empty();
        let send = Button::secondary("comment-send", "Gửi").enabled(ready);
        let send = send.on_click(cx.listener(|view, _, _, cx| view.submit_comment(cx)));
        let foot = div().flex().items_center().justify_between().child(caption("Ctrl+Enter để gửi", cx)).child(send);
        Some(list.child(field).child(foot))
    }

    /// The question of the pane that waits for an answer.
    pub(super) fn pane_question(&mut self, focus: &FocusHandle, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.open_editor()?;
        let loading = self.tasks.data.loading;
        let ready = !loading && !self.tasks.data.is_picking(&self.account.uin);
        let detail = &self.tasks.data.detail;
        if detail.confirm_discard {
            let body = task_props::discard_question(editor);
            let answer = cx.listener(|view, choice: &DialogChoice, _, cx| {
                let discard = *choice == DialogChoice::Confirm;
                if !discard {
                    view.tasks.data.detail.confirm_discard = false;
                }
                let save = *choice == DialogChoice::Alternate;
                view.use_task_pane(PaneInput { save, discard, ..PaneInput::default() }, cx);
            });
            let dialog = Dialog::new(
                focus,
                "Bỏ thay đổi chưa lưu?",
                body,
                "Bỏ thay đổi",
                "Tiếp tục sửa",
                move |choice, window, cx| {
                    answer(&choice, window, cx);
                },
            );
            return Some(dialog.alternate("Lưu").danger().enabled(ready).into_any_element());
        }
        if editor.operation.is_none() || loading || detail.pending_dismissed {
            return None;
        }
        let answer = cx.listener(|view, choice: &DialogChoice, _, cx| {
            if *choice == DialogChoice::Confirm {
                view.use_task_pane(PaneInput { save: true, ..PaneInput::default() }, cx);
            } else {
                view.tasks.data.detail.pending_dismissed = true;
                cx.notify();
            }
        });
        let body =
            "Chưa rõ lần lưu vừa rồi đã hoàn tất hay chưa. Bấm Thử lưu lại để kiểm tra; ứng dụng không tạo bản trùng.";
        let dialog = Dialog::new(
            focus,
            "Lần lưu trước chưa có kết quả",
            body,
            "Thử lưu lại",
            "Đóng",
            move |choice, window, cx| {
                answer(&choice, window, cx);
            },
        );
        Some(dialog.enabled(ready).into_any_element())
    }

    /// Properties without a value yet, as the row below the tiles.
    fn inline_adds(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let missing = Prop::missing(self.open_editor()?);
        if missing.is_empty() {
            return None;
        }
        let title = caption("Thêm", cx).strong();
        Some(div().flex().flex_col().gap(pt(8.0)).child(title).child(self.add_chips(&missing, window, cx)))
    }

    /// The same as a column of a wide pane.
    fn adds_column(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(editor) = self.open_editor() else { return div() };
        let missing = Prop::missing(editor);
        if missing.is_empty() {
            return div();
        }
        let appointment = editor.task.content.kind == TaskKind::Appointment;
        let title = if appointment { "Thêm vào lịch hẹn" } else { "Thêm vào công việc" };
        let chips = self.add_chips(&missing, window, cx).flex_col().items_start();
        div().flex().flex_col().gap(pt(6.0)).child(caption(title, cx).strong()).child(chips)
    }
}

/// Text of a popover's explanation, as wide as the popover.
pub(super) fn card_note(text: impl Into<SharedString>, width: f32, cx: &App) -> AnyElement {
    caption(text, cx).w(pt(width)).into_any_element()
}
