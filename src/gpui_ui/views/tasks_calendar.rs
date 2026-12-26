//! The calendar: a month or week of days with their tasks, and the agenda of the chosen day.

use chrono::{Datelike, NaiveDate};
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window,
};

use super::tasks_nav::one_line;
use super::tasks_page::{caption, scrolled};
use super::tasks_row::{on_top, RowShape};
use super::workspace::Workspace;
use crate::app_core::model::task_rows::Shown;
use crate::gpui_ui::components::button::{Button, IconButton};
use crate::gpui_ui::components::notice::{section_header, Notice, Tone};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::segmented::Segmented;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt};
use crate::personal_tasks::TaskKind;
use crate::task_calendar::{project, visible_dates, CalendarView};
use crate::ui_core::date_pick::{month_title, WEEKDAYS};
use crate::ui_core::lucide;
use crate::ui_core::note_board::preview;
use crate::ui_core::task_words::{date_label, long_date, RowFamily};
use crate::ui_core::type_scale::TextRole;

const AGENDA_WIDTH: f32 = 300.0;
/// Width from which the agenda is beside the days.
const AGENDA_BESIDE: f32 = 900.0;
const GAP: f32 = 4.0;
/// Narrowest day; below seven of them every day gets a line.
const DAY_MIN: f32 = 64.0;

impl Workspace {
    pub(super) fn render_task_calendar(
        &mut self,
        width: f32,
        now: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = &self.tasks.data.view;
        let (kind, selected) = (view.calendar, view.selected);
        let dates = visible_dates(selected, kind).unwrap_or_default();
        let head = self.calendar_header(&dates, cx);
        let about = caption("Lịch hiển thị từng kỳ lặp. Hoàn thành hoặc hủy chỉ áp dụng cho kỳ đang xem.", cx);
        let agenda = self.tasks.agenda_scroll.clone();
        let days = self.tasks.calendar_scroll.clone();
        let body = if kind == CalendarView::Day {
            let rows = self.agenda(selected, now, window, cx);
            scrolled("task-calendar", &days, rows, window, cx)
        } else if width >= AGENDA_BESIDE {
            let grid = self.day_grid(width - AGENDA_WIDTH - 16.0, &dates, window, cx);
            let rows = self.agenda(selected, now, window, cx);
            let rows = scrolled("task-agenda", &agenda, rows, window, cx).flex_none().w(pt(AGENDA_WIDTH));
            let grid = scrolled("task-calendar", &days, grid, window, cx);
            div().flex().flex_1().min_h_0().gap(pt(8.0)).child(grid).child(rows.h_full())
        } else {
            let grid = self.day_grid(width, &dates, window, cx);
            let rows = self.agenda(selected, now, window, cx).pt(pt(12.0));
            scrolled("task-calendar", &days, div().flex().flex_col().child(grid).child(rows), window, cx)
        };
        div().flex().flex_col().flex_1().min_h_0().gap(pt(8.0)).child(head).child(about).child(body).into_any_element()
    }

    /// The days on show and how to move between them.
    fn calendar_header(&self, dates: &[NaiveDate], cx: &Context<Self>) -> Div {
        let pal = palette(cx);
        let view = &self.tasks.data.view;
        let today = chrono::Local::now().date_naive();
        let title = match (view.calendar, dates.first(), dates.last()) {
            (CalendarView::Month, ..) => month_title(view.selected),
            (CalendarView::Week, Some(first), Some(last)) => {
                format!("{} – {}", first.format("%d/%m"), last.format("%d/%m/%Y"))
            }
            _ => long_date(view.selected),
        };
        let turn = |forward: bool| {
            cx.listener(move |view: &mut Self, _: &gpui::ClickEvent, _, cx| {
                view.tasks.data.view.shift_date(forward);
                cx.notify();
            })
        };
        let back = Button::secondary("calendar-today", "Hôm nay").enabled(view.selected != today);
        let back = back.on_click(cx.listener(move |view, _, _, cx| {
            view.tasks.data.view.selected = today;
            cx.notify();
        }));
        let kinds = [(CalendarView::Day, "Ngày"), (CalendarView::Week, "Tuần"), (CalendarView::Month, "Tháng")];
        let page = cx.weak_entity();
        let kinds = Segmented::new("calendar-kind", view.calendar, kinds, move |kind, _, cx| {
            let _ = page.update(cx, |view, cx| {
                view.tasks.data.view.calendar = kind;
                cx.notify();
            });
        });
        let before = IconButton::new("calendar-before", lucide::CHEVRON_LEFT, "Khoảng ngày trước");
        let after = IconButton::new("calendar-after", lucide::CHEVRON_RIGHT, "Khoảng ngày sau");
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(8.0))
            .child(before.on_click(turn(false)))
            .child(after.on_click(turn(true)))
            .child(div().role_text(TextRole::Title).strong().text_color(pal.text_primary).child(title))
            .child(back)
            .child(div().flex_1())
            .child(kinds)
    }

    /// Occurrences of `date` in the open list, as the filter leaves them.
    fn tasks_on(&self, date: NaiveDate) -> anyhow::Result<Vec<(usize, i64)>> {
        let data = &self.tasks.data;
        let mut rows = crate::task_work::occurrence_rows(&data.tasks, &data.view.filter, date, &chrono::Local)?;
        rows.retain(|(index, _)| data.view.scope.is_none_or(|list| data.tasks[*index].content.list_id == Some(list)));
        Ok(rows)
    }

    /// Cells of a month or week, Monday first.
    fn day_grid(&self, width: f32, dates: &[NaiveDate], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let room = width - crate::gpui_ui::scrolling::BAR_ROOM;
        let across = if room >= 7.0 * DAY_MIN { 7 } else { 1 };
        let cell_width = ((room - GAP * (across as f32 - 1.0)) / across as f32).floor();
        let mut grid = div().flex().flex_col().gap(pt(GAP));
        if across == 7 {
            let title = |name| caption(name, cx).flex().justify_center().w(pt(cell_width)).h(pt(18.0));
            grid = grid.child(div().flex().gap(pt(GAP)).children(WEEKDAYS.map(title)));
        }
        for week in dates.chunks(across) {
            let cells: Vec<_> =
                week.iter().map(|date| self.day_cell(*date, cell_width, across == 1, window, cx)).collect();
            grid = grid.child(div().flex().gap(pt(GAP)).children(cells));
        }
        grid
    }

    fn day_cell(
        &self,
        date: NaiveDate,
        width: f32,
        line: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let view = &self.tasks.data.view;
        let month = view.calendar == CalendarView::Month;
        let (height, most) = match (line, month) {
            (true, _) => (None, 4),
            (false, true) => (Some(104.0), 3),
            (false, false) => (Some(240.0), 8),
        };
        let rows = self.tasks_on(date).unwrap_or_default();
        let fits = if rows.len() > most { most - 1 } else { rows.len() };
        let more = rows.len() - fits;
        let height = height.unwrap_or(36.0 + 23.0 * fits as f32 + if more > 0 { 18.0 } else { 0.0 });
        let today = date == chrono::Local::now().date_naive();
        let in_month = !month || (date.year(), date.month()) == (view.selected.year(), view.selected.month());
        let ink = match (today, in_month) {
            (true, _) => pal.primary_fg,
            (false, true) => pal.text_primary,
            (false, false) => pal.text_muted,
        };
        let number = if line { date_label(date) } else { date.day().to_string() };
        let number = div()
            .absolute()
            .top(pt(3.0))
            .left(pt(if line { 9.0 } else { 4.0 }))
            .flex()
            .items_center()
            .h(pt(22.0))
            .role_text(TextRole::Label)
            .strong()
            .text_color(ink)
            .map(|el| {
                if line {
                    el.when(today, |el| el.px(pt(6.0)).ml(pt(-6.0)).rounded(pt(11.0)).bg(pal.primary))
                } else {
                    el.justify_center().w(pt(22.0)).rounded(pt(11.0)).when(today, |el| el.bg(pal.primary))
                }
            })
            .child(number);
        let pills: Vec<_> =
            rows.iter().take(fits).map(|(index, at)| self.calendar_pill(*index, *at, window, cx)).collect();
        let rest = (more > 0).then(|| caption(format!("+{more} mục"), cx));
        let pick = Self::on_click(cx, move |view, _, cx| {
            view.tasks.data.view.selected = date;
            cx.notify();
        });
        let name = format!("{}, {} mục", date_label(date), rows.len());
        Press::new(SharedString::from(format!("day-cell-{date}")), name)
            .radius(8.0)
            .on_click(Some(pick))
            .render(window, cx)
            .items_start()
            .w(pt(width))
            .h(pt(height))
            .bg(pal.bg_elevated)
            .hover(|style| style.bg(pal.bg_hover))
            .border(pt(1.0))
            .border_color(if date == view.selected { pal.primary } else { pal.border })
            .child(number)
            .child(
                div().flex().flex_col().w_full().gap(pt(3.0)).px(pt(5.0)).pt(pt(29.0)).children(pills).children(rest),
            )
            .into_any_element()
    }

    /// One occurrence in a day: its time and title.
    fn calendar_pill(&self, index: usize, at: i64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = palette(cx);
        let data = &self.tasks.data;
        let series = &data.tasks[index];
        let projected = project(series, at).ok();
        let task = projected.as_ref().unwrap_or(series);
        let time = chrono::DateTime::from_timestamp_millis(at)
            .map(|time| time.with_timezone(&chrono::Local).format("%H:%M").to_string())
            .unwrap_or_default();
        let text = SharedString::from(format!("{time} {}", preview(&task.content.title, 60)));
        let (fill, ink) = match (task.content.kind, task.content.state.terminal()) {
            (_, true) => (pal.bg_hover, pal.text_muted),
            (TaskKind::Appointment, false) => (pal.primary.opacity(34.0 / 255.0), pal.primary_text),
            (TaskKind::Work, false) => (pal.bg_hover, pal.text_primary),
        };
        let id = series.id;
        let open = Self::on_click(cx, move |view, _, cx| {
            if let Some(id) = id {
                view.open_task(id, cx);
            }
        });
        let bright = fill.opacity(1.4_f32.min(1.0 / fill.a.max(0.01)));
        let pill = Press::new(SharedString::from(format!("pill-{}-{at}", id.unwrap_or_default())), text.clone())
            .enabled(!data.loading)
            .tooltip(Some(text.clone()))
            .on_click(Some(open))
            .render(window, cx);
        let pill = pill
            .w_full()
            .h(pt(20.0))
            .px(pt(6.0))
            .bg(fill)
            .hover(move |style| style.bg(bright))
            .role_text(TextRole::Caption)
            .text_color(ink)
            .child(one_line(text));
        on_top(pill).w_full().into_any_element()
    }

    /// The tasks of one day as full rows.
    fn agenda(&self, date: NaiveDate, now: i64, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let (rows, error) = match self.tasks_on(date) {
            Ok(rows) => (rows, None),
            Err(error) => (Vec::new(), Some(Notice::new("agenda-error", Tone::Danger, error.to_string()))),
        };
        let none = rows.is_empty().then(|| {
            div().role_text(TextRole::Body).text_color(pal.text_secondary).child("Chưa có mục trong ngày này.")
        });
        let title = section_header(long_date(date), Some(rows.len()), false, cx);
        let rows: Vec<_> = rows
            .into_iter()
            .map(|(index, at)| {
                let shown = Shown::new(&self.tasks.data.tasks, index, Some(at), now);
                self.task_row(&shown, RowShape::default(), RowFamily::default(), window, cx)
            })
            .collect();
        div().flex().flex_col().gap(pt(6.0)).children(error).child(title).children(none).children(rows)
    }
}
