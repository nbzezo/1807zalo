//! The timeline: a bar from start to deadline for every task, which can be dragged, and arrows from
//! the tasks others wait for.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, point, AnyElement, AppContext, Bounds, ClickEvent, Context, Div, DragMoveEvent, Empty, Hsla,
    InteractiveElement, IntoElement, ParentElement, PathBuilder, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::tasks_list::on_release;
use super::tasks_nav::one_line;
use super::tasks_page::{caption, scrolled};
use super::workspace::Workspace;
use crate::app_core::model::task_rows;
use crate::app_core::model::task_view::{bar_patch, BarPart, TimelineDrag};
use crate::gpui_ui::components::button::{IconButton, TextButton};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::components::tooltip;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, pt_px};
use crate::personal_tasks::{PersonalTask, TaskKind, TaskRepeat};
use crate::task_work::TaskPatch;
use crate::ui_core::lucide;
use crate::ui_core::note_board::preview;
use crate::ui_core::task_board::{day_offset, timeline_span, TimelineScale, TimelineSpan};
use crate::ui_core::type_scale::TextRole;

/// Width of the column with the names.
const NAMES: f32 = 220.0;
const ROW: f32 = 28.0;
const HEADER: f32 = 36.0;
/// Width of the ends of a bar that change its days.
const HANDLE: f32 = 6.0;
/// Half the diagonal of a milestone.
const MILESTONE: f32 = 7.0;
const HINT: &str =
    "Kéo thanh để dời lịch · kéo hai đầu để đổi ngày bắt đầu, hạn · bấm vào lưới của việc chưa có ngày để đặt hạn";

/// The part of a bar the pointer holds.
struct BarHold {
    id: i64,
    part: BarPart,
    /// Where the pointer took hold of it.
    from: Rc<Cell<Pixels>>,
}

impl Render for BarHold {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The days on show.
#[derive(Clone, Copy)]
struct Grid {
    first: NaiveDate,
    days: i64,
    day: f32,
    width: f32,
    scale: TimelineScale,
    today: NaiveDate,
    /// The time in milliseconds.
    now: i64,
}

impl Grid {
    /// Left edge of `date`.
    fn x(&self, date: NaiveDate) -> f32 {
        day_offset(self.first, date) as f32 * self.day
    }

    fn dates(self) -> impl Iterator<Item = NaiveDate> {
        (0..self.days).filter_map(move |offset| self.first.checked_add_signed(Duration::days(offset)))
    }
}

/// Left and right edge of a bar.
type Ends = (f32, f32);

/// Where a bar is while `drag` moves it.
fn bar_ends(grid: &Grid, id: i64, span: TimelineSpan, drag: Option<TimelineDrag>) -> Ends {
    let shift = |part: BarPart| {
        let drag = drag.filter(|drag| drag.id == id && drag.part == part);
        drag.map_or(0.0, |drag| drag.days(grid.day) as f32 * grid.day)
    };
    let whole = shift(BarPart::Whole);
    let left = grid.x(span.start) + whole + shift(BarPart::Start);
    let right = (grid.x(span.end) + grid.day + whole + shift(BarPart::End)).max(left + grid.day * 0.5);
    (left.min(right - 2.0), right)
}

/// The turns of an arrow, and where its tip is.
type Arrow = ([(f32, f32); 4], (f32, f32));

/// Dashed arrows from the end of one bar to the start of another, relative to the first name.
fn arrows(lines: Vec<Arrow>, ink: Hsla) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut gpui::App| {
        let unit = pt_px(1.0, window);
        let at = |(x, y): (f32, f32)| bounds.origin + point(unit * x, unit * y);
        for (turns, tip) in &lines {
            let mut path = PathBuilder::stroke(unit * 1.2).dash_array(&[unit * 4.0, unit * 3.0]);
            path.move_to(at(turns[0]));
            turns.iter().skip(1).for_each(|turn| path.line_to(at(*turn)));
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
            let mut head = PathBuilder::fill();
            head.move_to(at(*tip));
            head.line_to(at((tip.0 - 6.0, tip.1 - 4.0)));
            head.line_to(at((tip.0 - 6.0, tip.1 + 4.0)));
            head.close();
            if let Ok(head) = head.build() {
                window.paint_path(head, ink);
            }
        }
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

fn diamond(ink: Hsla) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut gpui::App| {
        let half = pt_px(MILESTONE, window);
        let at = |x: f32, y: f32| bounds.center() + point(half * x, half * y);
        let mut path = PathBuilder::fill();
        path.move_to(at(0.0, -1.0));
        for corner in [at(1.0, 0.0), at(0.0, 1.0), at(-1.0, 0.0)] {
            path.line_to(corner);
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

impl Workspace {
    pub(super) fn render_task_timeline(
        &mut self,
        width: f32,
        now: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let today = chrono::Local::now().date_naive();
        let view = &self.tasks.data.view;
        let (scale, first) = (view.timeline_scale, view.timeline_first);
        let day = scale.day_width();
        let grid_width = (width - NAMES).max(day * 7.0);
        let days = (grid_width / day).floor().max(7.0) as i64;
        let first = first.unwrap_or(today - Duration::days(days / 5));
        let grid = Grid { first, days, day, width: grid_width, scale, today, now };
        let tools = self.timeline_tools(today, cx);
        let head = Self::timeline_header(grid, cx);
        let rows = task_rows::timeline(&self.tasks.data.tasks, &self.tasks.data.sections, view, now);
        let body = if rows.is_empty() {
            let pal = palette(cx);
            let none = "Không có công việc nào trong kiểu xem này.";
            div().flex_1().role_text(TextRole::Body).text_color(pal.text_muted).child(none)
        } else {
            let rows = self.timeline_rows(&rows, grid, window, cx);
            let handle = self.tasks.timeline_scroll.clone();
            scrolled("task-timeline", &handle, rows, window, cx)
        };
        div().flex().flex_col().flex_1().min_h_0().gap(pt(8.0)).child(tools).child(head).child(body).into_any_element()
    }

    fn timeline_tools(&self, today: NaiveDate, cx: &Context<Self>) -> Div {
        let page = cx.weak_entity();
        let scales = Segmented::new(
            "timeline-scale",
            self.tasks.data.view.timeline_scale,
            TimelineScale::ALL,
            move |scale, _, cx| {
                let _ = page.update(cx, |view, cx| {
                    view.tasks.data.view.timeline_scale = scale;
                    cx.notify();
                });
            },
        );
        let back = TextButton::new("timeline-today", None, "Hôm nay").on_click(cx.listener(|view, _, _, cx| {
            view.tasks.data.view.timeline_first = None;
            cx.notify();
        }));
        let turn = |forward: bool| {
            cx.listener(move |view: &mut Self, _: &ClickEvent, _, cx| {
                view.tasks.data.view.shift_timeline(forward, today);
                cx.notify();
            })
        };
        let before = IconButton::new("timeline-before", lucide::CHEVRON_LEFT, "Lùi").on_click(turn(false));
        let after = IconButton::new("timeline-after", lucide::CHEVRON_RIGHT, "Tới").on_click(turn(true));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(8.0))
            .child(scales)
            .child(back)
            .child(before)
            .child(after)
            .child(caption(HINT, cx).flex_1().min_w_0())
    }

    fn timeline_header(grid: Grid, cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let labels = grid.dates().filter_map(|date| {
            let label = grid.scale.label(date)?;
            let ink = if date == grid.today { pal.primary } else { pal.text_muted };
            let lines = label.split('\n').map(|line| div().whitespace_nowrap().child(line.to_owned()));
            let place = div().absolute().left(pt(grid.x(date) + 2.0)).top_0().h(pt(HEADER)).flex().flex_col();
            Some(place.justify_center().text_color(ink).children(lines))
        });
        let days = div().relative().w(pt(grid.width)).h_full().overflow_hidden().role_text(TextRole::Caption);
        let name = div().flex_none().w(pt(NAMES)).pl(pt(8.0)).role_text(TextRole::Label).strong();
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(HEADER))
            .border_b(pt(1.0))
            .border_color(pal.border)
            .child(name.text_color(pal.text_secondary).child("Công việc"))
            .child(days.children(labels))
    }

    /// The rows over the days, whose weekends are shaded, and the arrows over them.
    fn timeline_rows(
        &self,
        rows: &[(usize, Option<TimelineSpan>)],
        grid: Grid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pal = palette(cx);
        let tasks = &self.tasks.data.tasks;
        let drag = self.tasks.data.view.timeline_drag;
        let mut bars: HashMap<i64, (Ends, f32)> = HashMap::new();
        for (place, (index, span)) in rows.iter().enumerate() {
            if let (Some(id), Some(span)) = (tasks[*index].id, span) {
                bars.insert(id, (bar_ends(&grid, id, *span, drag), (place as f32 + 0.5) * ROW));
            }
        }
        let lines = rows.iter().filter_map(|(index, _)| {
            let task = &tasks[*index];
            Some((task, bars.get(&task.id?)?))
        });
        let lines = lines.flat_map(|(task, (to, to_y))| {
            task.content.after.iter().filter_map(|before| bars.get(before)).map(|(from, from_y)| {
                let (start, end) = ((NAMES + from.1, *from_y), (NAMES + to.0, *to_y));
                let bend = start.0 + 8.0;
                ([start, (bend, start.1), (bend, end.1), end], end)
            })
        });
        let lines: Vec<_> = lines.collect();
        let shade = |date: NaiveDate| {
            div().absolute().top_0().bottom_0().left(pt(NAMES + grid.x(date))).w(pt(grid.day)).bg(pal.bg_input_track)
        };
        let is_weekend = |date: &NaiveDate| date.weekday().num_days_from_monday() >= 5;
        let weekends: Vec<Div> = if grid.scale == TimelineScale::Month {
            Vec::new()
        } else {
            grid.dates().filter(is_weekend).map(shade).collect()
        };
        let middle = grid.x(grid.today) + grid.day * 0.5;
        let line = (0.0..=grid.width)
            .contains(&middle)
            .then(|| div().absolute().top_0().bottom_0().left(pt(NAMES + middle - 0.75)).w(pt(1.5)).bg(pal.danger));
        let drawn: Vec<_> =
            rows.iter().map(|(index, span)| self.timeline_row(&tasks[*index], *span, grid, window, cx)).collect();
        let follow = cx.listener(|view, event: &DragMoveEvent<BarHold>, window, cx| {
            let hold = event.drag(cx);
            let dx = (event.event.position.x - hold.from.get()) / pt_px(1.0, window);
            let drag = TimelineDrag { id: hold.id, part: hold.part, dx };
            view.tasks.data.view.timeline_drag = Some(drag);
            cx.notify();
        });
        let held = cx.has_active_drag().then(|| on_release(cx, Self::release_bar));
        div()
            .relative()
            .flex()
            .flex_col()
            .on_drag_move(follow)
            .children(weekends)
            .children(line)
            .children(drawn)
            .child(arrows(lines, pal.text_secondary))
            .children(held)
    }

    /// The pointer let go of a bar: change the days of its task.
    fn release_bar(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.tasks.data.view.timeline_drag.take() else { return };
        let data = &self.tasks.data;
        let days = drag.days(data.view.timeline_scale.day_width());
        let Some(task) = data.tasks.iter().find(|task| task.id == Some(drag.id)) else { return };
        let target = (drag.id, task.revision);
        if let Some(patch) = bar_patch(drag.part, timeline_span(task, &chrono::Local), days) {
            self.patch_tasks(vec![target], patch, cx);
        }
        cx.notify();
    }

    fn timeline_row(
        &self,
        task: &PersonalTask,
        span: Option<TimelineSpan>,
        grid: Grid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(id) = task.id else { return div().into_any_element() };
        let pal = palette(cx);
        let done = task.content.state.terminal();
        let title = preview(task.content.title.trim(), 40);
        let open = Self::on_click(cx, move |view, _, cx| view.open_task(id, cx));
        let name = Press::new(("timeline-name", id as u64), title.clone())
            .tooltip(Some("Mở công việc".into()))
            .on_click(Some(open))
            .render(window, cx);
        let name = name
            .w(pt(NAMES))
            .h_full()
            .pl(pt(8.0))
            .pr(pt(6.0))
            .role_text(TextRole::Label)
            .text_color(if done { pal.text_muted } else { pal.text_primary })
            .child(one_line(title));
        let days = match span {
            Some(span) => self.timeline_bar(id, task, span, grid, window, cx),
            None => Self::undated(id, task.revision, grid, window, cx),
        };
        let days = div().relative().flex_none().w(pt(grid.width)).h_full().overflow_hidden().child(days);
        div()
            .id(("timeline-row", id as u64))
            .relative()
            .flex()
            .flex_none()
            .h(pt(ROW))
            .hover(|style| style.bg(pal.bg_hover))
            .child(name)
            .child(days)
            .into_any_element()
    }

    /// The days of a task without any: a click on one makes it the deadline.
    fn undated(id: i64, revision: i64, grid: Grid, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = place.clone();
        let spot = canvas(move |bounds, _, _| measured.set(bounds), |_, (), _, _| ()).absolute().inset_0();
        let pick = cx.listener(move |view, event: &ClickEvent, window, cx| {
            let ClickEvent::Mouse(mouse) = event else { return };
            let x = (mouse.up.position.x - place.get().left()) / pt_px(1.0, window);
            let day = grid.first.checked_add_signed(Duration::days((x / grid.day).floor() as i64));
            view.patch_tasks(vec![(id, revision)], TaskPatch::Due(day), cx);
        });
        let hint = "Bấm vào ngày để đặt hạn";
        Press::new(("timeline-place", id as u64), hint)
            .tooltip(Some(hint.into()))
            .on_click(Some(Rc::new(pick)))
            .render(window, cx)
            .size_full()
            .pl(pt(6.0))
            .child(spot)
            .child(caption("Chưa có ngày", cx))
            .into_any_element()
    }

    fn timeline_bar(
        &self,
        id: i64,
        task: &PersonalTask,
        span: TimelineSpan,
        grid: Grid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let done = task.content.state.terminal();
        let late = !done && task.content.due_at_ms.is_some_and(|due| due < grid.now);
        let ink = if done {
            pal.text_muted
        } else if late {
            pal.danger
        } else {
            pal.primary
        };
        let (left, right) = bar_ends(&grid, id, span, self.tasks.data.view.timeline_drag);
        let extra = if span.milestone { 6.0 } else { 0.0 };
        let bar = div().absolute().top(pt(6.0)).h(pt(ROW - 12.0));
        let shape = if span.milestone {
            let middle = (left + right) * 0.5;
            let place = div().absolute().top(pt(ROW * 0.5 - MILESTONE)).left(pt(middle - MILESTONE));
            place.size(pt(2.0 * MILESTONE)).child(diamond(ink))
        } else {
            let fill = ink.opacity(if done { 0.5 } else { 0.85 });
            div().absolute().top(pt(6.0)).left(pt(left)).w(pt(right - left)).h(pt(ROW - 12.0)).rounded(pt(4.0)).bg(fill)
        };
        let fixed = task.content.repeat != TaskRepeat::Once;
        let area = div().absolute().inset_0().child(shape);
        if fixed {
            return area.into_any_element();
        }
        let hold = |part: BarPart| BarHold { id, part, from: Rc::default() };
        let take = |hold: &BarHold, _: gpui::Point<Pixels>, window: &mut Window, cx: &mut gpui::App| {
            hold.from.set(window.mouse_position().x);
            let (id, part, from) = (hold.id, hold.part, hold.from.clone());
            cx.new(|_| BarHold { id, part, from })
        };
        let open = Self::on_click(cx, move |view, _, cx| view.open_task(id, cx));
        let (start, end) = (span.start.format("%d/%m"), span.end.format("%d/%m"));
        let tip = if task.content.start_at_ms.is_some() && task.content.due_at_ms.is_some() {
            format!("{start} → {end}")
        } else {
            end.to_string()
        };
        let key = SharedString::from(format!("timeline-bar-{id}"));
        let whole = bar
            .id(key.clone())
            .left(pt(left - extra))
            .w(pt(right - left + 2.0 * extra))
            .cursor_grab()
            .on_drag(hold(BarPart::Whole), take)
            .on_click({
                let open = open.clone();
                move |event, window, cx| open(event, window, cx)
            });
        let whole = tooltip::attach(whole, key.into(), tip.into(), window, cx);
        let ends = (!span.milestone && task.content.kind == TaskKind::Work).then(|| {
            let end = |part: BarPart, x: f32, name: &'static str| {
                div()
                    .id((name, id as u64))
                    .absolute()
                    .top(pt(6.0))
                    .h(pt(ROW - 12.0))
                    .left(pt(x))
                    .w(pt(HANDLE))
                    .cursor_col_resize()
                    .occlude()
                    .on_drag(hold(part), take)
                    .on_click({
                        let open = open.clone();
                        move |event, window, cx| open(event, window, cx)
                    })
            };
            [end(BarPart::Start, left, "timeline-start"), end(BarPart::End, right - HANDLE, "timeline-end")]
        });
        area.child(whole).when_some(ends, |el, ends| el.children(ends)).into_any_element()
    }
}
