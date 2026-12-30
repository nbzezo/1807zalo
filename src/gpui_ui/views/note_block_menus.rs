//! Menus of the blocks of a note: the kinds "/" offers, and what the handle of a block does.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, canvas, deferred, div, px, Anchor, App, Bounds, Context, Div, InteractiveElement, IntoElement, KeyDownEvent,
    MouseDownEvent, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::note_block_drag::BlockDrag;
use super::note_block_marks::paper;
use super::note_block_row::gutter_look;
use super::note_blocks::NoteBlocks;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::popup::{arrow_keys, surface, MENU_PRIORITY, POPOVER_PAD};
use crate::gpui_ui::components::press::{ClickHandler, Press};
use crate::gpui_ui::shortcuts::DuplicateBlock;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px, Palette};
use crate::note_blocks::BlockKind;
use crate::personal_notes::NoteColor;
use crate::ui_core::lucide;
use crate::ui_core::note_block_edit::{kind_about, kind_icon, Op};
use crate::ui_core::type_scale::{self, TextRole};

/// Width of the "/" menu, the height of its rows and the most they take together.
const SLASH_WIDTH: f32 = 320.0;
const SLASH_ROW: f32 = 40.0;
const SLASH_LIST: f32 = 7.0 * SLASH_ROW;
/// Everything of the menu but its rows, with the room around it.
const SLASH_REST: f32 = 84.0;
const SLASH_ICON: f32 = 28.0;
const HANDLE_WIDTH: f32 = 224.0;
const KINDS_HEIGHT: f32 = 330.0;

/// A page of the menu of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Main,
    Kinds,
    Colors,
}

/// The menu that is open on a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Menu {
    pub key: u64,
    pub panel: Panel,
    /// It hangs on the bar over the selected text, which keeps the keys.
    pub in_bar: bool,
}

fn divider(cx: &App) -> Div {
    div().flex().items_center().h(pt(6.0)).child(div().w_full().h(pt(1.0)).bg(palette(cx).border))
}

impl NoteBlocks {
    /// Kinds that fit what follows "/", under the text.
    pub(super) fn slash_menu(
        &mut self,
        index: usize,
        page: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let kinds = self.slash_kinds(index)?;
        self.edit.slash_step(0, kinds.len());
        let (pal, picked, key) = (palette(cx), self.edit.slash_pick, self.key(index));
        let mut rows = Vec::with_capacity(kinds.len());
        for (place, kind) in kinds.iter().copied().enumerate() {
            let pick: ClickHandler = Rc::new(cx.listener(move |view, _, window, cx| {
                if let Some(index) = view.place_of(key) {
                    view.apply(Op::Slash(index, kind), window, cx);
                }
            }));
            let row = Press::new(("note-slash", place), kind.name()).role(Role::MenuItem).on_click(Some(pick));
            let row = row.render(window, cx).w_full().h(pt(SLASH_ROW)).px(pt(8.0)).gap(pt(10.0));
            let words = div().flex_1().min_w_0().flex().flex_col();
            let words = words
                .child(div().role_text(TextRole::Body).line_height(pt(18.0)).child(kind.name()))
                .child(caption(kind_about(kind), &pal).line_height(pt(15.0)));
            rows.push(
                row.when(place == picked, |el| el.bg(pal.bg_selected))
                    .on_mouse_move(cx.listener(move |view, _, _, cx| {
                        if view.edit.slash_pick != place {
                            view.edit.slash_pick = place;
                            cx.notify();
                        }
                    }))
                    .child(kind_box(kind, &pal))
                    .child(words)
                    .child(caption(kind.hint(), &pal)),
            );
        }
        let nothing =
            rows.is_empty().then(|| div().px(pt(8.0)).py(pt(4.0)).child(caption("Không có loại khối phù hợp", &pal)));
        let state = self.field(index)?.read(cx);
        let text = state.input_bounds();
        // In a text of several lines the menu belongs to the one being typed.
        let caret = state.prepaint_caret_geometry().map(|caret| caret.cursor_bounds());
        let beside = |gap: Pixels, line: Pixels| if gap > line * 0.6 { gap } else { px(0.0) };
        let (over, under) = caret.map_or((px(0.0), px(0.0)), |caret| {
            let line = caret.size.height;
            (beside(caret.top() - text.top(), line), beside(text.bottom() - caret.bottom(), line))
        });
        let (unit, high) = (pt_px(1.0, window), window.viewport_size().height);
        let (above, below) = ((text.top() + over) / unit, (high - text.bottom() + under) / unit);
        let up = below < SLASH_LIST + SLASH_REST && above > below;
        let room = (if up { above } else { below } - SLASH_REST).clamp(2.0 * SLASH_ROW, SLASH_LIST);
        let list = div().id("note-slash-list").flex().flex_col().max_h(pt(room)).overflow_y_scroll();
        let list = list.track_scroll(&self.slash_scroll).children(rows);
        let keys = div().px(pt(8.0)).pt(pt(6.0)).pb(pt(3.0)).child(caption("↑↓ chọn · Enter chèn · Esc đóng", &pal));
        let card = div()
            .id("note-slash-menu")
            .occlude()
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_mouse_down_out(cx.listener(|view, event: &MouseDownEvent, _, cx| {
                view.clicked_beside_menu(event.position, cx);
            }))
            .flex()
            .flex_col()
            .w(pt(SLASH_WIDTH))
            .p(pt(6.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(10.0))
            .shadow(popup_shadow(&pal, window))
            .child(div().px(pt(8.0)).py(pt(4.0)).child(caption("Khối cơ bản", &pal)))
            .children(nothing)
            .child(list)
            .child(divider(cx))
            .child(keys);
        let popup = anchored().snap_to_window_with_margin(pt_px(4.0, window)).child(card);
        let popup = if up { popup.anchor(Anchor::BottomLeft) } else { popup };
        let place = self.under_text(index, page);
        let place = match (up, under > px(0.0)) {
            (true, _) => place.top_0().mt(pt(over / unit - 4.0)),
            (false, true) => place.mt(pt(4.0 - under / unit)),
            (false, false) => place,
        };
        Some(place.child(deferred(popup).with_priority(MENU_PRIORITY)))
    }

    /// Dots left of a block that open its menu and that it is dragged by.
    pub(super) fn handle(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const NAME: &str = "Tùy chọn khối · kéo để di chuyển";
        let key = self.key(index);
        let menu = self.menu.filter(|menu| menu.key == key && !menu.in_bar);
        let press = Press::new(("note-handle", key), "Tùy chọn khối")
            .tooltip((menu.is_none() && self.drop.is_none()).then(|| NAME.into()))
            .radius(4.0)
            .expanded(menu.is_some())
            .on_click(Some(Rc::new(cx.listener(move |view, _, window, cx| {
                if view.menu.is_some_and(|menu| menu.key == key && !menu.in_bar) {
                    return view.close_menu(window, cx);
                }
                view.edit.slash = None;
                view.menu = Some(Menu { key, panel: Panel::Main, in_bar: false });
                view.menu_from = window.focused(cx);
                let focus = view.menu_focus.get_or_insert_with(|| cx.focus_handle()).clone();
                window.defer(cx, move |window, cx| focus.focus(window, cx));
                cx.notify();
            }))));
        let press = gutter_look(press.render(window, cx), lucide::GRIP_VERTICAL, &palette(cx));
        let drag = BlockDrag::of(self, index, cx);
        let press = press.on_drag(drag, |drag, _, _, cx| drag.card(cx));
        div().relative().child(press).children(menu.map(|menu| self.handle_menu(menu, window, cx)))
    }

    fn handle_menu(&self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let place = Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let seen = place.clone();
        let measure = canvas(move |area, _, _| seen.set(area), |_, (), _, _| {}).absolute().inset_0();
        let key = menu.key;
        let rows = self.panel(menu, window, cx);
        let focus = self.menu_focus.clone();
        let card = surface(POPOVER_PAD, window, cx)
            .id("note-block-menu")
            .occlude()
            .when_some(focus, |card, focus| {
                let keys = cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        "escape" => view.close_menu(window, cx),
                        "delete" => view.choose(key, Op::Remove, window, cx),
                        _ => return arrow_keys(&focus, event, window, cx),
                    }
                    cx.stop_propagation();
                });
                card.when_some(self.menu_focus.as_ref(), |card, focus| card.track_focus(focus)).on_key_down(keys)
            })
            .on_action(cx.listener(move |view, _: &DuplicateBlock, window, cx| {
                view.choose(key, Op::Duplicate, window, cx);
            }))
            .on_mouse_down_out(cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                if !place.get().contains(&event.position) {
                    view.close_menu(window, cx);
                }
            }))
            .child(rows);
        let popup = anchored().snap_to_window_with_margin(pt_px(4.0, window)).child(card);
        let under = div().absolute().left_0().bottom(pt(-2.0)).child(deferred(popup).with_priority(MENU_PRIORITY));
        div().absolute().inset_0().child(measure).child(under)
    }

    /// Close the menu of a block; the text that had the cursor gets the keys back.
    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        let had_keys = self.menu_focus.as_ref().is_some_and(|focus| focus.contains_focused(window, cx));
        if !menu.in_bar && had_keys {
            match self.menu_from.take() {
                Some(from) => from.focus(window, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }

    /// Do what a row of the menu of the block `key` says.
    fn choose(&mut self, key: u64, op: fn(usize) -> Op, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.place_of(key) {
            self.chosen(index, op(index), window, cx);
        }
    }

    fn chosen(&mut self, index: usize, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        let in_bar = self.menu.take().is_some_and(|menu| menu.in_bar);
        if in_bar && matches!(op, Op::Convert(..) | Op::Color(..)) {
            return self.apply_in_place(op, window, cx);
        }
        self.edit.focus = Some((index, None));
        self.apply(op, window, cx);
    }

    /// Show another page of the open menu.
    fn turn(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.menu {
            menu.panel = panel;
            cx.notify();
        }
    }

    /// The rows of a page of the menu of a block. The row that leads to a page and the one that
    /// leads back are one element, so the keys stay on it.
    pub(super) fn panel(&self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = div().flex().flex_col().w(pt(HANDLE_WIDTH));
        let Some(index) = self.place_of(menu.key) else { return page };
        let (kind, color, key) = (self.blocks[index].kind, self.blocks[index].color, menu.key);
        let turn = |id: &'static str, text: &'static str, to: Panel, cx: &mut Context<Self>| {
            MenuItem::new(id, text).on_click(cx.listener(move |view, _, _, cx| view.turn(to, cx)))
        };
        let act =
            |id: &'static str, glyph: &'static str, text: &'static str, op: fn(usize) -> Op, cx: &mut Context<Self>| {
                let act = cx.listener(move |view, _, window, cx| view.choose(key, op, window, cx));
                MenuItem::new(id, text).icon(glyph).on_click(act)
            };
        match menu.panel {
            Panel::Main => page
                .child(
                    turn("note-kinds", "Chuyển thành", Panel::Kinds, cx).icon(lucide::ARROW_LEFT_RIGHT).shortcut("›"),
                )
                .child(turn("note-colors", "Màu nền", Panel::Colors, cx).icon(lucide::PALETTE).shortcut("›"))
                .child(act("note-copy", lucide::COPY, "Nhân bản", Op::Duplicate, cx).shortcut("Ctrl+D"))
                .child(divider(cx))
                .child(act("note-remove", lucide::TRASH_2, "Xóa khối", Op::Remove, cx).danger().shortcut("Del")),
            Panel::Kinds => {
                let rows = BlockKind::ALL.into_iter().enumerate().map(|(place, to)| {
                    let pick = cx.listener(move |view, _, window, cx| match view.place_of(key) {
                        Some(index) if to != kind => view.chosen(index, Op::Convert(index, to), window, cx),
                        _ => view.close_menu(window, cx),
                    });
                    let item = MenuItem::new(("note-kind", place), to.name()).on_click(pick);
                    let item = if to == kind { item.shortcut("✓") } else { item };
                    match kind_icon(to) {
                        Some(glyph) => item.icon(glyph),
                        None => item.icon(lucide::LETTER_T),
                    }
                });
                let rows: Vec<_> = rows.collect();
                let list = div().id("note-kind-list").flex().flex_col().max_h(pt(KINDS_HEIGHT)).overflow_y_scroll();
                let back = (!menu.in_bar)
                    .then(|| turn("note-kinds", "Chuyển thành", Panel::Main, cx).icon(lucide::CHEVRON_LEFT));
                let line = back.is_some().then(|| divider(cx));
                page.children(back).children(line).child(list.children(rows))
            }
            Panel::Colors => {
                let mut dots = Vec::new();
                for to in NoteColor::PICKER {
                    let pick: ClickHandler = Rc::new(cx.listener(move |view, _, window, cx| {
                        if let Some(index) = view.place_of(key) {
                            view.chosen(index, Op::Color(index, to), window, cx);
                        }
                    }));
                    dots.push(swatch(to, to == color, pick, window, cx));
                }
                let dots = div().flex().flex_wrap().gap(pt(4.0)).p(pt(8.0)).children(dots);
                page.child(turn("note-colors", "Màu nền", Panel::Main, cx).icon(lucide::CHEVRON_LEFT))
                    .child(divider(cx))
                    .child(dots)
            }
        }
    }
}

fn caption(text: &'static str, pal: &Palette) -> Div {
    div().flex_none().role_text(TextRole::Caption).text_color(pal.text_muted).child(text)
}

/// Sign of a kind in the "/" menu.
fn kind_box(kind: BlockKind, pal: &Palette) -> Div {
    let sign = div().flex().flex_none().items_center().justify_center().size(pt(SLASH_ICON)).rounded(pt(6.0));
    let sign = sign.bg(pal.bg_elevated).border(pt(1.0)).border_color(pal.border).text_color(pal.text_primary);
    let letters = |text: &'static str| div().role_text(TextRole::Label).strong().child(text).into_any_element();
    sign.child(match kind {
        BlockKind::Heading1 => letters("H1"),
        BlockKind::Heading2 => letters("H2"),
        BlockKind::Heading3 => letters("H3"),
        _ => match kind_icon(kind) {
            Some(glyph) => icon(glyph, type_scale::size(TextRole::Body)).into_any_element(),
            None => letters("T"),
        },
    })
}

/// Dot that gives the block a color.
fn swatch(color: NoteColor, chosen: bool, act: ClickHandler, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let pal = palette(cx);
    let name = SharedString::from(color.name());
    let (width, edge) = if chosen { (2.0, pal.primary) } else { (1.0, pal.border) };
    let dot = div().size(pt(16.0 + width)).rounded(pt(8.0 + width)).border(pt(width)).border_color(edge);
    Press::new(("note-color", color as usize), name.clone())
        .tooltip(Some(name))
        .on_click(Some(act))
        .render(window, cx)
        .size(pt(20.0))
        .justify_center()
        .child(dot.bg(paper(&pal, color).unwrap_or(pal.bg_elevated)))
}
