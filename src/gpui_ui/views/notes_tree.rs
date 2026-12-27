//! Beside a note that fills its page: the tree of pages at the left, and the headings of the note
//! at the right.

use gpui::{
    div, AnyElement, AppContext, Context, Div, Empty, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::notes_card::card_tool;
use super::notes_page::{now_ms, NewNote};
use super::workspace::{Columns, Workspace};
use crate::gpui_ui::components::button::IconButton;
use crate::gpui_ui::components::context_menu::{context_menu, MenuRow};
use crate::gpui_ui::components::menu::{MenuItem, NavItem, NavMark};
use crate::gpui_ui::components::notice::section_header;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, through, transparent, view_size};
use crate::personal_notes::{page_icon, PersonalNote};
use crate::ui_core::note_board::{preview, title_or_untitled};
use crate::ui_core::note_tree::{self, page_name, MAX_DEPTH};
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::{lucide, title_bar};

pub(super) const WIDTH: f32 = 260.0;
/// How far a subpage stands in from its parent.
const INDENT: f32 = 14.0;
/// Narrowest window with the headings beside the note, and their width.
const HEADINGS_FROM: f32 = 1320.0;
const HEADINGS_WIDTH: f32 = 200.0;
const HEADING_ROW: f32 = 19.0;

/// A page dragged to another place in the tree.
struct CarriedPage(i64);

impl Render for CarriedPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The emoji of the page, or else `glyph`.
fn page_mark(note: &PersonalNote, glyph: &'static str) -> NavMark {
    page_icon(&note.title).map_or(NavMark::Icon(glyph), |emoji| NavMark::Emoji(emoji.to_owned().into()))
}

impl Workspace {
    fn open_page_of_tree(&mut self, id: Option<i64>, cx: &mut Context<Self>) {
        let found = self.notes.data.board.notes.iter().find(|note| note.id == id).cloned();
        if let Some(note) = found.filter(|note| self.note_is_free(note.id, cx)) {
            self.edit_note(note, None, cx);
        }
    }

    fn new_page(&mut self, parent: Option<i64>, cx: &mut Context<Self>) {
        if let Some(mut note) = self.fresh_note(cx) {
            let around = self.notes.data.board.notes.iter().find(|note| parent.is_some() && note.id == parent);
            note.color = around.map_or(note.color, |parent| parent.color);
            note.parent_id = parent;
            self.edit_note(note, None, cx);
        }
    }

    fn move_page(&mut self, id: i64, parent: Option<i64>, cx: &mut Context<Self>) {
        if !note_tree::can_move(&self.notes.data.board.notes, id, parent) {
            return;
        }
        let (account, clock) = (self.account.uin.clone(), self.notes.clock(cx));
        let step = self.notes.data.move_page(&account, id, parent, clock, now_ms());
        self.apply_card_step(step, cx);
        self.save_note_soon(cx);
    }

    /// `place` with what lets a page be dropped on it, to go below `parent`.
    fn takes_pages(&self, place: impl IntoElement, parent: Option<i64>, cx: &Context<Self>) -> Div {
        let (view, primary) = (cx.entity(), palette(cx).primary);
        let frame = div().absolute().inset(pt(-0.75)).rounded(pt(6.0)).border(pt(1.5)).border_color(transparent());
        let frame = frame
            .drag_over::<CarriedPage>(move |style, page, _, cx| {
                let can = note_tree::can_move(&view.read(cx).notes.data.board.notes, page.0, parent);
                if can {
                    style.border_color(primary)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |view, page: &CarriedPage, _, cx| view.move_page(page.0, parent, cx)));
        div().relative().flex_1().min_w_0().child(place).child(frame)
    }

    /// `note` and, unless it is folded, its subpages.
    fn tree_rows(
        &self,
        note: &PersonalNote,
        depth: usize,
        current: Option<i64>,
        rows: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let board = &self.notes.data.board;
        let Some(id) = note.id else { return };
        let children = note_tree::children(&board.notes, id);
        let open = !board.folded.contains(&id);
        let fold = if children.is_empty() {
            div().flex_none().w(pt(20.0)).into_any_element()
        } else {
            let (glyph, hint) =
                if open { (lucide::CHEVRON_DOWN, "Thu gọn") } else { (lucide::CHEVRON_RIGHT, "Mở rộng") };
            let turn = Self::on_click(cx, move |view, _, cx| {
                let folded = &mut view.notes.data.board.folded;
                if !folded.remove(&id) {
                    folded.insert(id);
                }
                cx.notify();
            });
            let name = format!("note-fold-{id}");
            card_tool(name, glyph, hint, palette(cx).text_muted, turn, window, cx).into_any_element()
        };
        let row = NavItem::new(
            ("note-page", id as u64),
            page_mark(note, lucide::FILE_TEXT),
            page_name(note),
            Some(id) == current,
        );
        let row = if children.is_empty() { row } else { row.count(children.len(), false) };
        let row = row.on_click(cx.listener(move |view, _, _, cx| view.open_page_of_tree(Some(id), cx)));
        let row = div().id(("note-page-grip", id as u64)).w_full().child(row);
        let row = row.on_drag(CarriedPage(id), |page, _, _, cx| {
            let id = page.0;
            cx.new(|_| CarriedPage(id))
        });
        let view = cx.entity();
        let menu = context_menu(("note-page-menu", id as u64), 180.0, row, move |close, _, _| {
            let (view, close) = (view.clone(), close.clone());
            let add = MenuItem::new("note-page-add", "Thêm trang con").icon(lucide::PLUS);
            let add = add.on_click(move |_, window, cx| {
                close(window, cx);
                view.update(cx, |view, cx| view.new_page(Some(id), cx));
            });
            vec![MenuRow::from(add)]
        });
        let line = div().flex().flex_none().items_center().w_full().gap(pt(2.0)).pl(pt(depth as f32 * INDENT));
        rows.push(line.child(fold).child(self.takes_pages(menu, Some(id), cx)).into_any_element());
        if open && depth < MAX_DEPTH {
            for child in children {
                self.tree_rows(child, depth + 1, current, rows, window, cx);
            }
        }
    }

    /// Back to the board, new pages, shortcuts, and every page with its subpages.
    pub(super) fn note_tree(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let notes = &self.notes.data.board.notes;
        let current = self.open_draft().and_then(|draft| draft.note.id);
        let shortcut = |name: &str, at: usize, mark, text: String, note: &PersonalNote| {
            let id = note.id;
            let row = NavItem::new(SharedString::from(format!("note-{name}-{at}")), mark, text, id == current);
            row.on_click(cx.listener(move |view, _, _, cx| view.open_page_of_tree(id, cx)))
        };
        let space = || div().flex_none().into_any_element();
        let heading = |text: &'static str| section_header(text, None, false, cx);

        let quick = NavItem::new("note-quick", NavMark::Icon(lucide::PENCIL), "Ghi nhanh", false);
        let quick = quick.hint("Ghi chú mới (Ctrl+N)");
        let quick = quick.on_click(cx.listener(|view, _, _, cx| view.new_note(NewNote::Text, cx)));
        let mut rows = vec![quick.into_any_element()];
        let recent = note_tree::recent(notes);
        if !recent.is_empty() {
            rows.extend([space(), heading("Gần đây").into_any_element()]);
            for (at, note) in recent.into_iter().enumerate() {
                let mark = page_mark(note, lucide::HISTORY);
                rows.push(shortcut("recent", at, mark, page_name(note), note).into_any_element());
            }
        }
        let reminded = note_tree::reminded(notes);
        if !reminded.is_empty() {
            rows.extend([space(), heading("Có nhắc lịch").into_any_element()]);
            for (at, note) in reminded.into_iter().enumerate() {
                let row = shortcut("reminded", at, page_mark(note, lucide::BELL), page_name(note), note);
                let due = note.reminder.as_ref().map(|reminder| reminder.due_at_ms);
                rows.push(row.hint(format!("Nhắc lúc {}", crate::task_editor::format_time(due))).into_any_element());
            }
        }
        rows.push(space());
        let pinned: Vec<_> = notes.iter().filter(|note| note.pinned).collect();
        if !pinned.is_empty() {
            rows.push(heading("Đã ghim").into_any_element());
            for (at, note) in pinned.into_iter().enumerate() {
                let mark = NavMark::Icon(lucide::PIN);
                rows.push(shortcut("pinned", at, mark, title_or_untitled(note), note).into_any_element());
            }
            rows.push(space());
        }
        rows.push(div().flex().w_full().child(self.takes_pages(heading("Trang của tôi"), None, cx)).into_any_element());
        let roots = note_tree::roots(notes);
        if roots.is_empty() {
            let none = div().role_text(TextRole::Caption).text_color(pal.text_muted).child("Chưa có trang nào.");
            rows.push(none.into_any_element());
        }
        for root in roots {
            self.tree_rows(root, 0, current, &mut rows, window, cx);
        }

        let new = IconButton::new("note-new-page", lucide::PLUS, "Trang mới");
        let new = new.on_click(cx.listener(|view, _, _, cx| view.new_page(None, cx)));
        let title = div().flex_1().role_text(TextRole::Title).strong().text_color(pal.text_primary).child("Ghi chú");
        let back = NavItem::new("note-to-board", NavMark::Icon(lucide::LAYOUT_GRID), "Về bảng thẻ", false);
        let back = back.on_click(cx.listener(|view, _, _, cx| view.toggle_full_page(cx)));
        let list = div()
            .id("note-tree")
            .flex()
            .flex_col()
            .size_full()
            .gap(pt(6.0))
            .pr(pt(BAR_ROOM))
            .overflow_y_scroll()
            .track_scroll(&self.notes.tree_scroll)
            .children(rows);
        let bar = scrolling::bar(&self.notes.tree_scroll, window, cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(WIDTH))
            .h_full()
            .gap(pt(6.0))
            .px(pt(10.0))
            .py(pt(12.0))
            .bg(through(&pal, pal.bg_sidebar))
            .border_r(pt(1.0))
            .border_color(through(&pal, pal.border))
            .child(div().flex().flex_none().items_start().child(title).child(new))
            .child(div().flex_none().child(back))
            .child(div().flex_none())
            .child(div().relative().flex_1().min_h_0().child(list).child(bar))
    }

    /// "Trên trang này", over the right side of a full page in a wide window.
    pub(super) fn note_headings(&self, columns: Columns, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let is_full = self.notes.data.editor.full_page && self.shows_note();
        let hidden = self.notes.data.import.is_some() || self.chooses_note_file();
        let (width, _) = view_size(window);
        if !is_full || hidden || width < HEADINGS_FROM || columns.height <= 0.0 {
            return None;
        }
        let headings = note_tree::outline(&self.open_draft()?.note);
        if headings.is_empty() {
            return None;
        }
        let pal = palette(cx);
        let rows = headings.into_iter().map(|heading| {
            let block = heading.block;
            let go = cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                view.notes.data.editor.blocks.scroll_to = Some(block);
                cx.notify();
            });
            div()
                .id(("note-heading", block))
                .pl(pt(f32::from(heading.level.saturating_sub(1)) * 12.0))
                .h(pt(HEADING_ROW))
                .truncate()
                .cursor_pointer()
                .role_text(TextRole::Label)
                .text_color(pal.text_secondary)
                .on_mouse_down(MouseButton::Left, go)
                .child(written(preview(&heading.text, 40)))
        });
        let rows: Vec<_> = rows.collect();
        let title =
            div().role_text(TextRole::Caption).strong().mb(pt(3.0)).text_color(pal.text_muted).child("Trên trang này");
        let list = div().absolute().right(pt(32.0)).top(pt(96.0 - title_bar::HEIGHT)).w(pt(HEADINGS_WIDTH));
        Some(list.flex().flex_col().gap(pt(6.0)).child(title).children(rows))
    }
}
