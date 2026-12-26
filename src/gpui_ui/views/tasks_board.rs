//! The board: a column for every state, between which cards are dragged.

use gpui::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window,
};

use super::tasks_page::{caption, scrolled_when_long};
use super::tasks_row::CardDrag;
use super::workspace::Workspace;
use crate::app_core::model::task_rows;
use crate::gpui_ui::components::notice::section_header;
use crate::gpui_ui::scrolling;
use crate::gpui_ui::theme::{palette, pt};
use crate::personal_tasks::TaskState;
use crate::task_work::TaskPatch;
use crate::ui_core::task_board::state_rank;

const GAP: f32 = 10.0;
const MIN_COLUMN: f32 = 220.0;
/// Finished cards shown; the list has the rest.
const DONE_LIMIT: usize = 50;

impl Workspace {
    pub(super) fn render_task_board(
        &mut self,
        width: f32,
        now: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = palette(cx);
        let columns = task_rows::board(&self.tasks.data.tasks, &self.tasks.data.view, now);
        let column_width = ((width - GAP * 3.0) / 4.0).max(MIN_COLUMN);
        let mut row = div().flex().h_full().gap(pt(GAP));
        for (place, (state, name, cards)) in columns.into_iter().enumerate() {
            let limit = if state == TaskState::Completed { DONE_LIMIT } else { usize::MAX };
            let mut list = div().flex().flex_col().gap(pt(6.0));
            if cards.is_empty() {
                list = list.child(caption("Kéo thẻ vào đây", cx));
            }
            for card in cards.iter().take(limit) {
                list = list.child(self.board_card(card, window, cx));
            }
            if cards.len() > limit {
                let more = format!("+{} mục cũ hơn. Dùng Danh sách để xem hết.", cards.len() - limit);
                list = list.child(caption(more, cx));
            }
            let dropped = cx.listener(move |view, drag: &CardDrag, _, cx| {
                if drag.state != state {
                    view.patch_tasks(vec![(drag.id, drag.revision)], TaskPatch::State(state), cx);
                }
            });
            const IDS: [&str; 4] = ["board-column-0", "board-column-1", "board-column-2", "board-column-3"];
            let handle = self.tasks.column_scrolls[place % IDS.len()].clone();
            let list = scrolled_when_long(IDS[place % IDS.len()], &handle, list, window, cx);
            let column = div()
                .id(("board", state_rank(state) as u64))
                .flex()
                .flex_col()
                .flex_none()
                .w(pt(column_width))
                .h_full()
                .p(pt(7.0))
                .gap(pt(8.0))
                .rounded(pt(12.0))
                .bg(pal.bg_input_track)
                .border(pt(1.0))
                .border_color(pal.border)
                .drag_over::<CardDrag>(move |style, _, _, _| style.border_color(pal.primary))
                .on_drop(dropped)
                .child(section_header(name, Some(cards.len()), false, cx))
                .child(list);
            row = row.child(column);
        }
        let hint = "Kéo thẻ sang cột khác để đổi trạng thái. Việc lặp lại hoàn thành theo từng kỳ ở Danh sách.";
        let handle = self.tasks.board_scroll.clone();
        let wide = column_width * 4.0 + GAP * 3.0 > width + 0.5;
        let area = div().id("tasks-board").size_full().overflow_x_scroll().track_scroll(&handle).child(row);
        let bar = wide.then(|| scrolling::bar_below(&handle, window, cx));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(pt(8.0))
            .child(caption(hint, cx))
            .child(div().relative().flex_1().min_h_0().child(area).children(bar))
            .into_any_element()
    }
}
