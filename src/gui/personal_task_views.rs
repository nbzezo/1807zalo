//! Tasks page extras: the timeline view, saved filters ("Bộ lọc đã lưu") and "Gửi vào hội
//! thoại", which only fills the composer of the chosen conversation (never sends).

use super::*;
use serde::{Deserialize, Serialize};

use super::board::{TimelineScale, TimelineSpan};
use crate::task_lists::TaskView;

/// Width of the task-name column of the timeline.
const TIMELINE_NAMES: f32 = 220.0;
/// Height of one timeline row.
const TIMELINE_ROW: f32 = 28.0;
/// Height of the timeline's date header.
const TIMELINE_HEADER: f32 = 36.0;
/// Grab width of a bar's two ends.
const BAR_HANDLE: f32 = 6.0;
/// Most tasks one summary message lists.
const SUMMARY_LIMIT: usize = 30;
/// Conversations listed in the send picker.
const SEND_PICKER_ROWS: usize = 40;

/// A saved view as stored: indexes into the choice lists, so renaming a choice keeps it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct ViewPayload {
    quick: usize,
    list: Option<i64>,
    grouping: usize,
    sort: usize,
    page: u8,
    columns: [bool; 5],
    /// Bắt đầu, Nhắc, Địa điểm (views saved before these columns existed have none).
    #[serde(default)]
    more_columns: [bool; 3],
    states: Vec<TaskState>,
    priorities: Vec<TaskPriority>,
    labels: Vec<i64>,
    thread: Option<String>,
    query: String,
}

/// Which part of a timeline bar is being dragged.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BarPart {
    Whole,
    Start,
    End,
}

/// A timeline bar being dragged: task, part and how far, in points.
#[derive(Clone, Copy)]
pub(super) struct TimelineDrag {
    id: i64,
    part: BarPart,
    dx: f32,
}

/// The "Gửi vào hội thoại" picker: the message to fill in and the conversation search.
pub(super) struct SendPick {
    text: String,
    query: String,
}

impl ZaloGuiApp {
    /// Tasks of the current view, as listed: filter, open list and "Việc của tôi" choice.
    fn view_tasks(&self, now: i64) -> Vec<&PersonalTask> {
        let tasks = &self.tasks_ui.tasks;
        let scope = self.tasks_ui.scope;
        let quick = self.tasks_ui.quick;
        crate::task_work::visible_indices(tasks, &self.tasks_ui.filter, None, now, &chrono::Local)
            .into_iter()
            .map(|index| &tasks[index])
            .filter(|task| scope.is_none_or(|list| task.content.list_id == Some(list)))
            .filter(|task| scope.is_some() || quick.matches(board::deadline_group(task, now, &chrono::Local), task.content.source.is_some()))
            .collect()
    }

    /// The current filter, grouping, sort, columns and view as a saved-view payload.
    fn view_payload(&self) -> String {
        let ui = &self.tasks_ui;
        let position = |found: Option<usize>| found.unwrap_or(0);
        let payload = ViewPayload {
            quick: position(QuickView::ALL.iter().position(|(view, _)| *view == ui.quick)),
            list: ui.scope,
            grouping: position(TaskGrouping::ALL.iter().position(|(grouping, _)| *grouping == ui.grouping)),
            sort: position(TaskSort::ALL.iter().position(|(sort, _)| *sort == ui.sort)),
            page: match ui.page_view {
                PageView::List => 0,
                PageView::Board => 1,
                PageView::Calendar => 2,
                PageView::Timeline => 3,
            },
            columns: [ui.columns.related, ui.columns.due, ui.columns.priority, ui.columns.state, ui.columns.labels],
            more_columns: [ui.columns.start, ui.columns.remind, ui.columns.location],
            states: ui.filter.states.clone(),
            priorities: ui.filter.priorities.clone(),
            labels: ui.filter.labels.clone(),
            thread: ui.filter.thread_id.clone(),
            query: ui.filter.query.clone(),
        };
        serde_json::to_string(&payload).unwrap_or_default()
    }

    /// Put a saved view back; a list that is gone falls back to "Việc của tôi".
    fn apply_view(&mut self, view: &TaskView) {
        let Ok(payload) = serde_json::from_str::<ViewPayload>(&view.payload) else {
            self.show_toast("Không đọc được bộ lọc này. Hãy lưu lại.");
            return;
        };
        let ui = &mut self.tasks_ui;
        ui.quick = QuickView::ALL.get(payload.quick).map_or(QuickView::All, |(view, _)| *view);
        ui.scope = payload.list.filter(|id| ui.lists.iter().any(|list| list.id == *id));
        ui.grouping = TaskGrouping::ALL.get(payload.grouping).map_or(TaskGrouping::Deadline, |(grouping, _)| *grouping);
        if ui.scope.is_none() && ui.grouping == TaskGrouping::Section {
            ui.grouping = TaskGrouping::Deadline;
        }
        ui.sort = TaskSort::ALL.get(payload.sort).map_or(TaskSort::Deadline, |(sort, _)| *sort);
        ui.page_view = match payload.page {
            1 => PageView::Board,
            2 => PageView::Calendar,
            3 => PageView::Timeline,
            _ => PageView::List,
        };
        let [related, due, priority, state, labels] = payload.columns;
        let [start, remind, location] = payload.more_columns;
        ui.columns = TaskColumns { related, due, priority, state, labels, start, remind, location, widths: ui.columns.widths };
        ui.filter = TaskFilter { query: payload.query, states: payload.states, priorities: payload.priorities, labels: payload.labels, thread_id: payload.thread };
        ui.active_view = Some(view.id);
        ui.page = 0;
        ui.cursor = None;
    }

    /// "Bộ lọc đã lưu" in the left column: each saved view, "+" to save the current one, and
    /// a right-click menu to rename or delete.
    pub(super) fn nav_views(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            nav_heading(ui, pal, "Bộ lọc đã lưu");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if controls::icon_button(ui, pal, lucide::PLUS, "Lưu bộ lọc, nhóm, sắp xếp và cột hiện tại", !self.tasks_ui.loading).clicked() {
                    self.tasks_ui.view_name = Some((None, String::new()));
                }
            });
        });
        if let Some((None, text)) = self.tasks_ui.view_name.as_mut() {
            match name_box(ui, text, "Tên bộ lọc, Enter để lưu", Id::unique("task_view_new")) {
                Some(Some(name)) => actions.list_op = Some(ListOp::SaveView { name, payload: self.view_payload() }),
                Some(None) => self.tasks_ui.view_name = None,
                None => {}
            }
        }
        if self.tasks_ui.views.is_empty() && self.tasks_ui.view_name.is_none() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Lưu tổ hợp lọc hay dùng để mở lại nhanh.").role(TextRole::Caption).color(pal.text_muted));
            });
        }
        let mut apply = None;
        for view in self.tasks_ui.views.clone() {
            if let Some((Some(id), text)) = self.tasks_ui.view_name.as_mut() {
                if *id == view.id {
                    match name_box(ui, text, "Tên mới, Enter để lưu", Id::unique(("task_view_rename", view.id))) {
                        Some(Some(name)) => actions.list_op = Some(ListOp::RenameView { id: view.id, name }),
                        Some(None) => self.tasks_ui.view_name = None,
                        None => {}
                    }
                    continue;
                }
            }
            let item = controls::NavItem { mark: controls::NavMark::Icon(lucide::LIST_FILTER), text: &view.name, count: None, alert: false };
            let response = controls::nav_item(ui, pal, &item, self.tasks_ui.active_view == Some(view.id));
            if response.clicked() {
                apply = Some(view.clone());
            }
            response.context_menu(|ui| {
                if controls::menu_item(ui, pal, Some(lucide::REFRESH), "Cập nhật theo bộ lọc hiện tại", None, true, false).clicked() {
                    actions.list_op = Some(ListOp::SaveView { name: view.name.clone(), payload: self.view_payload() });
                    ui.close();
                }
                if controls::menu_item(ui, pal, Some(lucide::PENCIL), "Đổi tên", None, true, false).clicked() {
                    self.tasks_ui.view_name = Some((Some(view.id), view.name.clone()));
                    ui.close();
                }
                if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa bộ lọc", None, true, true).clicked() {
                    actions.list_op = Some(ListOp::DeleteView { id: view.id });
                    ui.close();
                }
            });
        }
        if let Some(view) = apply {
            self.apply_view(&view);
        }
    }

    /// "Gửi tóm tắt vào hội thoại": the tasks of the current view as one message.
    pub(super) fn summary_message(&self, heading: &str, now: i64) -> String {
        let tasks: Vec<&PersonalTask> = self
            .view_tasks(now)
            .into_iter()
            .filter(|task| self.tasks_ui.quick == QuickView::Done || !task.content.state.terminal())
            .collect();
        board::summary_text(heading, &tasks, &chrono::Local, SUMMARY_LIMIT)
    }

    /// Open the conversation picker for `text`.
    pub(super) fn begin_send(&mut self, text: String) {
        self.tasks_ui.send = Some(SendPick { text, query: String::new() });
    }

    /// The conversation picker: the message (editable) and the conversations. Choosing one
    /// opens it with the message in its composer; the user reviews and sends it.
    pub(super) fn render_send_picker(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(pick) = self.tasks_ui.send.as_mut() else { return; };
        let mut chosen: Option<usize> = None;
        let mut cancel = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let threads = &self.acct.thread_data.threads;
        egui::Window::new("Gửi vào hội thoại")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("Tin được điền sẵn vào ô soạn tin. Bạn xem lại rồi tự bấm gửi.").role(TextRole::Label).color(pal.text_secondary));
                ui.add(egui::TextEdit::multiline(&mut pick.text).desired_rows(6).desired_width(f32::INFINITY)).named("Nội dung tin");
                ui.add(egui::TextEdit::singleline(&mut pick.query).hint_text("Tìm hội thoại").desired_width(f32::INFINITY)).named("Tìm hội thoại");
                let query = pick.query.trim().to_lowercase();
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    let mut shown = 0;
                    for (index, thread) in threads.iter().enumerate() {
                        if !query.is_empty() && !thread.name.to_lowercase().contains(&query) {
                            continue;
                        }
                        shown += 1;
                        if shown > SEND_PICKER_ROWS {
                            break;
                        }
                        let icon = if thread.is_group { lucide::USERS } else { lucide::USER };
                        if controls::menu_item(ui, pal, Some(icon), &thread.name, None, !pick.text.trim().is_empty(), false).clicked() {
                            chosen = Some(index);
                        }
                    }
                    if shown == 0 {
                        ui.label(RichText::new("Không có hội thoại phù hợp.").role(TextRole::Caption).color(pal.text_muted));
                    }
                });
                ui.horizontal(|ui| {
                    if controls::secondary_button(ui, pal, "Hủy", true).clicked() {
                        cancel = true;
                    }
                });
            });
        if let Some(index) = chosen {
            let text = pick.text.trim().to_owned();
            let name = threads.get(index).map(|thread| thread.name.clone()).unwrap_or_default();
            self.tasks_ui.send = None;
            self.switch_thread_with_draft(index);
            let input = &mut self.acct.composer.input_message;
            if input.trim().is_empty() {
                *input = text;
            } else {
                input.push('\n');
                input.push_str(&text);
            }
            self.show_toast(format!("Đã điền tin vào ô soạn của “{name}”. Hãy xem lại rồi bấm gửi."));
        } else if cancel {
            self.tasks_ui.send = None;
        }
    }

    /// Timeline: names on the left, a bar from start to deadline per task on a day grid,
    /// milestones for deadline-only work, today's line and arrows for "Sau việc".
    pub(super) fn tasks_timeline(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64, actions: &mut TaskActions) {
        let today = chrono::Local::now().date_naive();
        let scale = self.tasks_ui.timeline_scale;
        let day_width = scale.day_width();
        ui.horizontal(|ui| {
            controls::segmented(ui, pal, &mut self.tasks_ui.timeline_scale, &TimelineScale::ALL);
            if controls::text_button(ui, pal, None, "Hôm nay", true).clicked() {
                self.tasks_ui.timeline_first = None;
            }
            let step = i64::from(match scale {
                TimelineScale::Day => 7,
                TimelineScale::Week => 28,
                TimelineScale::Month => 90,
            });
            let first = self.tasks_ui.timeline_first;
            if controls::icon_button(ui, pal, lucide::CHEVRON_LEFT, "Lùi", true).clicked() {
                self.tasks_ui.timeline_first = Some(first.unwrap_or(today) - chrono::Duration::days(step));
            }
            if controls::icon_button(ui, pal, lucide::CHEVRON_RIGHT, "Tới", true).clicked() {
                self.tasks_ui.timeline_first = Some(first.unwrap_or(today) + chrono::Duration::days(step));
            }
            ui.label(RichText::new("Kéo thanh để dời lịch · kéo hai đầu để đổi ngày bắt đầu, hạn · bấm vào lưới của việc chưa có ngày để đặt hạn").role(TextRole::Caption).color(pal.text_muted));
        });
        let grid_width = (ui.available_width() - TIMELINE_NAMES).max(day_width * 7.0);
        let days = (grid_width / day_width).floor().max(7.0) as i64;
        let first = self.tasks_ui.timeline_first.unwrap_or(today - chrono::Duration::days(days / 5));
        let mut rows: Vec<(&PersonalTask, Option<TimelineSpan>)> = self
            .view_tasks(now)
            .into_iter()
            .filter(|task| task.content.state != TaskState::Cancelled)
            .map(|task| (task, board::timeline_span(task, &chrono::Local)))
            .collect();
        let section_rank = |task: &PersonalTask| {
            task.content.section_id.and_then(|id| self.tasks_ui.sections.iter().position(|section| section.id == id)).map_or(0, |at| at + 1)
        };
        rows.sort_by_key(|(task, span)| (span.is_none(), section_rank(task), span.map(|span| span.start), task.content.title.to_lowercase()));
        let (header, _) = ui.allocate_exact_size(Vec2::new(TIMELINE_NAMES + grid_width, TIMELINE_HEADER), Sense::hover());
        let grid_left = header.left() + TIMELINE_NAMES;
        let x_of = |day: chrono::NaiveDate| grid_left + board::day_offset(first, day) as f32 * day_width;
        let painter = ui.painter();
        painter.text(Pos2::new(header.left() + 8.0, header.center().y), egui::Align2::LEFT_CENTER, "Công việc", role_font_weighted(TextRole::Label, Weight::SemiBold), pal.text_secondary);
        for offset in 0..days {
            let day = first + chrono::Duration::days(offset);
            let x = grid_left + offset as f32 * day_width;
            use chrono::Datelike;
            let label = match scale {
                TimelineScale::Day => Some(format!("{}\n{}", day.day(), ["T2", "T3", "T4", "T5", "T6", "T7", "CN"][day.weekday().num_days_from_monday() as usize])),
                TimelineScale::Week => (day.weekday() == chrono::Weekday::Mon).then(|| day.format("%d/%m").to_string()),
                TimelineScale::Month => (day.day() == 1).then(|| format!("Th{}", day.month())),
            };
            if let Some(label) = label {
                let color = if day == today { pal.primary } else { pal.text_muted };
                painter.text(Pos2::new(x + 2.0, header.center().y), egui::Align2::LEFT_CENTER, label, role_font_weighted(TextRole::Caption, Weight::Regular), color);
            }
        }
        painter.hline(header.x_range(), header.bottom(), Stroke::new(1.0_f32, pal.border));
        if rows.is_empty() {
            ui.label(RichText::new("Không có công việc nào trong kiểu xem này.").role(TextRole::Body).color(pal.text_muted));
            return;
        }
        let drag = self.tasks_ui.timeline_drag;
        let mut new_drag = drag;
        let mut bars: HashMap<i64, Rect> = HashMap::new();
        let mut ended: Option<(i64, i64, BarPart, i64)> = None;
        egui::ScrollArea::vertical().id_salt("task_timeline").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (task, span) in &rows {
                let Some(id) = task.id else { continue; };
                let (row, response) = ui.allocate_exact_size(Vec2::new(TIMELINE_NAMES + grid_width, TIMELINE_ROW), Sense::hover());
                let grid = Rect::from_min_max(Pos2::new(grid_left, row.top()), row.max);
                let painter = ui.painter().clone();
                if response.hovered() {
                    painter.rect_filled(row, CornerRadius::ZERO, pal.bg_hover);
                }
                for offset in 0..days {
                    let day = first + chrono::Duration::days(offset);
                    use chrono::Datelike;
                    if scale != TimelineScale::Month && day.weekday().num_days_from_monday() >= 5 {
                        let x = grid_left + offset as f32 * day_width;
                        painter.rect_filled(Rect::from_min_size(Pos2::new(x, row.top()), Vec2::new(day_width, TIMELINE_ROW)), CornerRadius::ZERO, pal.bg_input_track);
                    }
                }
                let today_x = x_of(today) + day_width * 0.5;
                if grid.x_range().contains(today_x) {
                    painter.vline(today_x, row.y_range(), Stroke::new(1.5_f32, pal.danger));
                }
                let name_rect = Rect::from_min_max(row.min, Pos2::new(grid_left - 6.0, row.max.y));
                let name = ui.interact(name_rect, Id::unique(("timeline_name", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Mở công việc");
                let done = task.content.state.terminal();
                let ink = if done { pal.text_muted } else { pal.text_primary };
                let title = board_preview(&task.content.title, 40);
                painter.with_clip_rect(name_rect).text(Pos2::new(name_rect.left() + 8.0, name_rect.center().y), egui::Align2::LEFT_CENTER, title, role_font_weighted(TextRole::Label, Weight::Regular), ink);
                if name.clicked() {
                    actions.edit = Some((id, name.id));
                }
                let repeating = task.content.repeat != TaskRepeat::Once;
                let Some(span) = span else {
                    let cell = ui.interact(grid, Id::unique(("timeline_place", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Bấm vào ngày để đặt hạn");
                    if cell.clicked() {
                        if let Some(at) = cell.interact_pointer_pos() {
                            let day = first + chrono::Duration::days(((at.x - grid_left) / day_width).floor() as i64);
                            actions.patch = Some((vec![(id, task.revision)], TaskPatch::Due(Some(day))));
                        }
                    }
                    painter.text(Pos2::new(grid_left + 6.0, row.center().y), egui::Align2::LEFT_CENTER, "Chưa có ngày", role_font_weighted(TextRole::Caption, Weight::Regular), pal.text_muted);
                    continue;
                };
                let shift = |part: BarPart| drag.filter(|drag| drag.id == id && drag.part == part).map_or(0.0, |drag| (drag.dx / day_width).round() * day_width);
                let whole = shift(BarPart::Whole);
                let mut left = x_of(span.start) + whole + shift(BarPart::Start);
                let mut right = x_of(span.end) + day_width + whole + shift(BarPart::End);
                if right < left + day_width * 0.5 {
                    right = left + day_width * 0.5;
                }
                left = left.min(right - 2.0);
                let overdue = !done && task.content.due_at_ms.is_some_and(|due| due < now);
                let color = if done { pal.text_muted } else if overdue { pal.danger } else { pal.primary };
                let bar = Rect::from_min_max(Pos2::new(left, row.top() + 6.0), Pos2::new(right, row.bottom() - 6.0));
                let clip = painter.with_clip_rect(grid);
                if span.milestone {
                    let center = Pos2::new((left + right) * 0.5, row.center().y);
                    let size = 7.0;
                    clip.add(egui::Shape::convex_polygon(
                        vec![center + Vec2::new(0.0, -size), center + Vec2::new(size, 0.0), center + Vec2::new(0.0, size), center + Vec2::new(-size, 0.0)],
                        color,
                        Stroke::NONE,
                    ));
                } else {
                    clip.rect_filled(bar, CornerRadius::same(4), color.gamma_multiply(if done { 0.5 } else { 0.85 }));
                }
                bars.insert(id, bar);
                if repeating || task.id.is_none() {
                    continue;
                }
                let editable_ends = !span.milestone && task.content.kind == TaskKind::Work;
                let parts = [
                    (BarPart::Start, Rect::from_min_max(bar.left_top(), Pos2::new(bar.left() + BAR_HANDLE, bar.bottom())), editable_ends),
                    (BarPart::End, Rect::from_min_max(Pos2::new(bar.right() - BAR_HANDLE, bar.top()), bar.right_bottom()), editable_ends || span.milestone && task.content.kind == TaskKind::Work),
                    (BarPart::Whole, bar.expand2(Vec2::new(if span.milestone { 6.0 } else { 0.0 }, 0.0)), true),
                ];
                for (part, rect, enabled) in parts {
                    if !enabled || (part == BarPart::End && span.milestone) {
                        continue;
                    }
                    let handle = ui.interact(rect, Id::unique(("timeline_bar", id, part as u8)), Sense::click_and_drag());
                    let cursor = if part == BarPart::Whole { CursorIcon::Grab } else { CursorIcon::ResizeHorizontal };
                    let handle = handle.on_hover_cursor(cursor);
                    if handle.drag_started() {
                        new_drag = Some(TimelineDrag { id, part, dx: 0.0 });
                    }
                    if handle.dragged() {
                        if let Some(active) = new_drag.as_mut().filter(|active| active.id == id && active.part == part) {
                            active.dx += handle.drag_delta().x;
                        }
                    }
                    if handle.drag_stopped() {
                        let moved = new_drag.filter(|active| active.id == id && active.part == part).map_or(0, |active| (active.dx / day_width).round() as i64);
                        ended = Some((id, task.revision, part, moved));
                        new_drag = None;
                    } else if handle.clicked() {
                        actions.edit = Some((id, handle.id));
                    }
                    if handle.hovered() && part == BarPart::Whole {
                        let tip = match (task.content.start_at_ms, task.content.due_at_ms) {
                            (Some(_), Some(_)) => format!("{} → {}", span.start.format("%d/%m"), span.end.format("%d/%m")),
                            _ => span.end.format("%d/%m").to_string(),
                        };
                        handle.on_hover_text(tip);
                    }
                }
            }
            let stroke = Stroke::new(1.2_f32, pal.text_secondary);
            for (task, _) in &rows {
                let Some(to) = task.id.and_then(|id| bars.get(&id)) else { continue; };
                for before in &task.content.after {
                    let Some(from) = bars.get(before) else { continue; };
                    let start = Pos2::new(from.right(), from.center().y);
                    let end = Pos2::new(to.left(), to.center().y);
                    let bend = Pos2::new(start.x + 8.0, start.y);
                    let bend2 = Pos2::new(start.x + 8.0, end.y);
                    ui.painter().extend(egui::Shape::dashed_line(&[start, bend, bend2, end], stroke, 4.0, 3.0));
                    ui.painter().add(egui::Shape::convex_polygon(vec![end, end + Vec2::new(-6.0, -4.0), end + Vec2::new(-6.0, 4.0)], pal.text_secondary, Stroke::NONE));
                }
            }
        });
        if let Some((id, revision, part, moved)) = ended {
            if moved != 0 {
                let span = rows.iter().find(|(task, _)| task.id == Some(id)).and_then(|(_, span)| *span);
                let patch = match (part, span) {
                    (BarPart::Whole, _) => Some(TaskPatch::Shift(moved)),
                    (BarPart::Start, Some(span)) => Some(TaskPatch::Start(span.start + chrono::Duration::days(moved))),
                    (BarPart::End, Some(span)) => Some(TaskPatch::Due(Some(span.end + chrono::Duration::days(moved)))),
                    _ => None,
                };
                if let Some(patch) = patch {
                    actions.patch = Some((vec![(id, revision)], patch));
                }
            }
        }
        if new_drag.is_some() {
            ui.ctx().request_repaint();
        }
        self.tasks_ui.timeline_drag = new_drag;
    }
}

/// Short title for a timeline row.
fn board_preview(text: &str, chars: usize) -> String {
    super::note_board::preview(text.trim(), chars)
}
