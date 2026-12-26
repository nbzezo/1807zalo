//! Ctrl+P "Tìm trong mọi trang": the notes whose title or text has what is typed.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, ClickEvent, Context, Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{MoveDown, MoveUp};

use super::notes_fields::Field;
use super::workspace::Workspace;
use crate::app_core::model::note_editor::EditorFocus;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, view_size};
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::preview;
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::{lucide, title_bar};

const WIDTH: f32 = 560.0;
const TOP: f32 = 80.0;
/// Height of the line with the title of a result.
const HEAD_HEIGHT: f32 = 24.0;
const LIST_HEIGHT: f32 = 360.0;

impl Workspace {
    fn step_page_search(&mut self, step: isize, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let board = &mut self.notes.data.board;
        if let Some(search) = board.search.as_mut() {
            let count = search.hits(&board.notes).len();
            search.step(step, count);
            self.notes.search_scroll.scroll_to_item(search.pick);
            cx.notify();
        }
    }

    /// Open the result at `place`, or the one that is highlighted.
    pub(super) fn open_found_page(&mut self, place: Option<usize>, cx: &mut Context<Self>) {
        let board = &self.notes.data.board;
        let Some(search) = &board.search else { return };
        let hits = search.hits(&board.notes);
        let Some(hit) = hits.get(place.unwrap_or(search.pick)) else { return };
        let (note, block) = (board.notes[hit.note].clone(), hit.block);
        let show = move |view: &mut Self, _: &mut Context<Self>| {
            if let Some(block) = block {
                view.notes.data.editor.focus = Some(EditorFocus::Block(block));
            }
            view.notes.data.board.search = None;
        };
        self.edit_note(note, Some(Box::new(show)), cx);
    }

    /// The search, over the page of notes.
    pub(super) fn page_search(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let board = &self.notes.data.board;
        let search = board.search.as_ref().filter(|_| self.page() == Page::Notes)?;
        let pal = palette(cx);
        let hits = search.hits(&board.notes);
        let hint = if search.query.trim().is_empty() {
            Some("Gõ để tìm theo tiêu đề và nội dung. ↑/↓ để chọn, Enter để mở, Esc để đóng.")
        } else {
            hits.is_empty().then_some("Không tìm thấy trang nào.")
        };
        let hint = hint.map(|hint| div().role_text(TextRole::Caption).text_color(pal.text_muted).child(hint));
        let mut rows = Vec::new();
        for (at, hit) in hits.iter().enumerate() {
            let note = &board.notes[hit.note];
            let is_named = !note.title.trim().is_empty();
            let title = if is_named { preview(&note.title, 70) } else { "Không có tiêu đề".to_owned() };
            let head = div().flex().w_full().h(pt(HEAD_HEIGHT)).items_center().gap(pt(8.0));
            let head = head
                .child(icon(lucide::FILE_TEXT, 14.0).text_color(pal.text_muted))
                .child(div().flex_1().min_w_0().truncate().role_text(TextRole::Body).child(written(title.clone())));
            let excerpt = (!hit.excerpt.is_empty()).then(|| {
                let text = div().w_full().role_text(TextRole::Caption).text_color(pal.text_secondary);
                text.child(written(hit.excerpt.clone()))
            });
            let open = cx.listener(move |view, _: &ClickEvent, _, cx| view.open_found_page(Some(at), cx));
            let light = pal.bg_hover.opacity(0.6);
            let row = Press::new(("found-page", at), title)
                .on_click(Some(std::rc::Rc::new(open)))
                .render(window, cx)
                .flex_col()
                .items_start()
                .w_full()
                .gap(pt(6.0))
                .text_color(pal.text_primary)
                .when(at == search.pick, |row| row.bg(light))
                .hover(move |style| style.bg(light))
                .child(head)
                .children(excerpt);
            rows.push(row);
        }
        let scroll = &self.notes.search_scroll;
        let list = div().id("found-pages").flex().flex_col().gap(pt(6.0)).max_h(pt(LIST_HEIGHT)).pr(pt(BAR_ROOM));
        let list = list.overflow_y_scroll().track_scroll(scroll).children(rows);
        let name = "Tìm trong mọi trang";
        let field = TextField::new(self.notes.fields.state(Field::Pages), name).height(27.0).tight();
        let card = div()
            .id("page-search")
            .role(gpui::accesskit::Role::Dialog)
            .aria_label(name)
            .capture_action(cx.listener(|view, _: &MoveUp, _, cx| view.step_page_search(-1, cx)))
            .capture_action(cx.listener(|view, _: &MoveDown, _, cx| view.step_page_search(1, cx)))
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(WIDTH.min(view_size(window).0 - 32.0)))
            .p(pt(11.0))
            .gap(pt(6.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(popup_shadow(&pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .child(field)
            .child(div().flex_none())
            .children(hint)
            .child(div().relative().child(list).child(scrolling::bar(scroll, window, cx)));
        let place = div().absolute().inset_0().flex().items_start().justify_center();
        Some(place.pt(pt(TOP - title_bar::HEIGHT)).child(card))
    }
}
