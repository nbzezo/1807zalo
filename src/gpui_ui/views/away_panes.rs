//! An open note or task over the pages that are not its own, so that both can be written while a
//! conversation goes on.

use gpui::{deferred, AnyElement, App, Context, IntoElement, Window};

use super::notes_editor::{over_all, PaneLayer};
use super::workspace::{Columns, Workspace};
use crate::gpui_ui::components::detail_pane::screen;
use crate::gpui_ui::components::popup::DIALOG_PRIORITY;
use crate::ui_core::detail_pane::can_dock;
use crate::ui_core::hover_bar::Area;
use crate::ui_core::navigation::Page;

/// Room for the message box below the small bars.
const COMPOSER: f32 = 104.0;

impl Workspace {
    /// Whether a conversation is on screen.
    pub(super) fn in_chat(&self) -> bool {
        matches!(self.page(), Page::Messages | Page::Cloud)
    }

    /// Width of the list beside the conversation on screen.
    pub(super) fn list_beside(&self, columns: Columns) -> f32 {
        if self.in_chat() {
            columns.list_width
        } else {
            0.0
        }
    }

    /// How far the small bars of an open note and task stand above the lower edge of the page.
    pub(super) fn bar_rise(&self) -> f32 {
        if self.in_chat() {
            COMPOSER
        } else {
            0.0
        }
    }

    /// Whether the open task has its column on its own page.
    pub(super) fn task_docks(&self, screen: (f32, f32), cx: &App) -> bool {
        let open = self.page() == Page::Tasks && self.tasks.data.detail.editor.is_some();
        open && can_dock(screen.0) && self.tasks.pane.read(cx).state.pinned
    }

    /// Handler that puts the open task over the open note, or the other way round.
    pub(super) fn brings_forward(task: bool, cx: &Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let view = cx.weak_entity();
        move |_, cx| {
            let _ = view.update(cx, |view, cx| {
                if view.task_in_front != task {
                    view.task_in_front = task;
                    cx.notify();
                }
            });
        }
    }

    /// Take the open note and task along when another page is on screen.
    pub(super) fn carry_panes(&mut self, window: &Window, cx: &mut Context<Self>) {
        let page = self.page();
        if std::mem::replace(&mut self.drawn_page, page) == page {
            return;
        }
        let width = screen(window).0;
        if page != Page::Notes && self.shows_note() {
            self.notes.pane.update(cx, |pane, _| pane.state.carry(width));
        }
        if page != Page::Tasks && self.tasks.data.detail.editor.is_some() {
            self.tasks.away.update(cx, |pane, _| pane.state.carry(width));
        }
    }

    /// The open task over a page that is not its own.
    pub(super) fn away_task(
        &mut self,
        columns: Columns,
        note: &PaneLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PaneLayer {
        if self.page() == Page::Tasks || self.switching {
            return PaneLayer::default();
        }
        let screen = screen(window);
        let (right, bottom) = (screen.0 - columns.gap - note.taken(), columns.height - columns.gap);
        let page = Area { left: columns.nav_width, top: 0.0, right, bottom };
        self.render_task_pane(columns, (screen, page), note, window, cx).map_or_else(PaneLayer::default, PaneLayer::new)
    }

    /// The open note and task over the page, the one used last on top, and what the task asks.
    pub(super) fn floating_panes(
        &mut self,
        note: Option<AnyElement>,
        mut task: PaneLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut layers: Vec<AnyElement> = note.into_iter().collect();
        let at = if self.task_in_front { layers.len() } else { 0 };
        if let Some(task) = task.take_layer() {
            layers.insert(at, task);
        }
        if self.page() != Page::Tasks {
            let asks = self.task_cover(window, cx);
            layers.extend(asks.map(|asks| deferred(over_all(asks)).with_priority(DIALOG_PRIORITY).into_any_element()));
        }
        layers
    }
}
