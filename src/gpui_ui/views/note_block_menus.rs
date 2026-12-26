//! Menus of the blocks of a note: the kinds "/" offers, and what the handle of a block does.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, AnyElement, App, Context, Div, ElementId, InteractiveElement, IntoElement, MouseDownEvent,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};
use gpui_component::Selectable;

use super::note_block_marks::paper;
use super::note_block_row::gutter_look;
use super::note_blocks::NoteBlocks;
use crate::gpui_ui::components::menu::MenuItem;
use crate::gpui_ui::components::popup::{popover, Close, MENU_PRIORITY};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px};
use crate::note_blocks::{slash_matches, BlockKind};
use crate::personal_notes::NoteColor;
use crate::ui_core::lucide;
use crate::ui_core::note_block_edit::{kind_icon, Op};
use crate::ui_core::type_scale::TextRole;

/// Width of the rows of the "/" menu.
const SLASH_WIDTH: f32 = 260.0;
const HANDLE_WIDTH: f32 = 220.0;
const ROW_GAP: f32 = 6.0;

/// Dots left of a block that open its menu.
#[derive(IntoElement)]
struct Handle {
    id: ElementId,
    open: bool,
}

impl Selectable for Handle {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Handle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const NAME: &str = "Tùy chọn khối";
        let press = Press::new(self.id, NAME).tooltip((!self.open).then(|| NAME.into())).radius(4.0);
        gutter_look(press.render(window, cx), lucide::GRIP_VERTICAL, &palette(cx))
    }
}

/// Title of a group of rows.
fn title(text: &'static str, cx: &App) -> Div {
    div().role_text(TextRole::Caption).strong().text_color(palette(cx).text_muted).child(text)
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
        let block = &self.blocks[index];
        if !self.edit.slash_open(index, block) {
            return None;
        }
        let kinds = slash_matches(&block.text[1..]);
        self.edit.slash_step(0, kinds.len());
        let (pal, picked, key) = (palette(cx), self.edit.slash_pick, self.key(index));
        let rows = kinds.iter().enumerate().map(|(place, kind)| {
            let kind = *kind;
            let item = MenuItem::new(("note-slash", place), kind.name()).map(|item| match kind_icon(kind) {
                Some(glyph) => item.icon(glyph),
                None => item,
            });
            let item = if kind.hint().is_empty() { item } else { item.shortcut(kind.hint()) };
            let item = item.on_click(cx.listener(move |view, _, window, cx| {
                if let Some(index) = view.place_of(key) {
                    view.apply(Op::Slash(index, kind), window, cx);
                }
            }));
            div()
                .id(("note-slash-row", place))
                .rounded(pt(6.0))
                .when(place == picked, |el| el.bg(pal.bg_selected))
                .on_mouse_move(cx.listener(move |view, _, _, cx| {
                    if view.edit.slash_pick != place {
                        view.edit.slash_pick = place;
                        cx.notify();
                    }
                }))
                .child(item)
        });
        let rows: Vec<_> = rows.collect();
        let nothing = rows.is_empty().then(|| {
            div().role_text(TextRole::Label).text_color(pal.text_muted).child("Không có loại khối phù hợp")
        });
        let keys = div().role_text(TextRole::Caption).text_color(pal.text_muted);
        let card = div()
            .id("note-slash-menu")
            .occlude()
            // A click there leaves the text cursor where it is.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_mouse_down_out(cx.listener(|view, event: &MouseDownEvent, _, cx| {
                view.clicked_beside_menu(event.position, cx);
            }))
            .flex()
            .flex_col()
            .gap(pt(ROW_GAP))
            .w(pt(SLASH_WIDTH + 14.0))
            .p(pt(6.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(10.0))
            .shadow(popup_shadow(&pal, window))
            .child(title("Chèn khối", cx))
            .children(nothing)
            .children(rows)
            .child(keys.child("↑↓ chọn · Enter chèn · Esc đóng"));
        let popup = anchored().snap_to_window_with_margin(pt_px(4.0, window)).child(card);
        Some(self.under_text(index, page, window).child(deferred(popup).with_priority(MENU_PRIORITY)))
    }

    /// The handle of a block with its menu.
    pub(super) fn handle_menu(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let (key, view, count) = (self.key(index), cx.entity(), self.blocks.len());
        let (kind, color) = (self.blocks[index].kind, self.blocks[index].color);
        let trigger = Handle { id: ("note-handle", key).into(), open: false };
        let rows = move |close: &Close, window: &mut Window, cx: &mut App| {
            // The block may have moved since the menu was drawn.
            let act = |op: Rc<dyn Fn(usize) -> Op>| {
                let (view, close) = (view.clone(), close.clone());
                move |window: &mut Window, cx: &mut App| {
                    close(window, cx);
                    view.update(cx, |view, cx| {
                        if let Some(index) = view.place_of(key) {
                            view.apply(op(index), window, cx);
                        }
                    });
                }
            };
            let row = |id: &'static str, glyph: &'static str, text: &'static str, op: fn(usize) -> Op| {
                let act = act(Rc::new(op));
                MenuItem::new(id, text).icon(glyph).on_click(move |_, window, cx| act(window, cx))
            };
            let mut rows: Vec<AnyElement> = vec![title("Chuyển thành", cx).into_any_element()];
            rows.extend(BlockKind::ALL.into_iter().enumerate().map(|(place, to)| {
                let act = (to != kind).then(|| act(Rc::new(move |index| Op::Convert(index, to))));
                let close = close.clone();
                let item = MenuItem::new(("note-kind", place), to.name()).on_click(move |_, window, cx| match &act {
                    Some(act) => act(window, cx),
                    None => close(window, cx),
                });
                let glyph = if to == kind { Some(lucide::CHECK) } else { kind_icon(to) };
                match glyph {
                    Some(glyph) => item.icon(glyph).into_any_element(),
                    None => item.into_any_element(),
                }
            }));
            let swatches = NoteColor::PICKER.map(|to| swatch(to, to == color, Rc::new(act(Rc::new(move |index| Op::Color(index, to)))), window, cx));
            rows.push(divider(cx).into_any_element());
            rows.push(title("Màu nền", cx).into_any_element());
            rows.push(div().flex().flex_wrap().gap(pt(4.0)).w(pt(HANDLE_WIDTH)).children(swatches).into_any_element());
            rows.push(divider(cx).into_any_element());
            let up = row("note-up", lucide::CHEVRON_UP, "Lên trên", |index| Op::Move(index, -1));
            let down = row("note-down", lucide::CHEVRON_DOWN, "Xuống dưới", |index| Op::Move(index, 1));
            rows.push(up.shortcut("Alt+Shift+↑").enabled(index > 0).into_any_element());
            rows.push(down.shortcut("Alt+Shift+↓").enabled(index + 1 < count).into_any_element());
            rows.push(row("note-copy", lucide::COPY, "Nhân bản", Op::Duplicate).into_any_element());
            rows.push(row("note-remove", lucide::TRASH_2, "Xóa khối", Op::Remove).danger().into_any_element());
            vec![div().flex().flex_col().gap(pt(ROW_GAP)).children(rows).into_any_element()]
        };
        popover(("note-block-menu", key), trigger, HANDLE_WIDTH, rows).on_open_change(cx.listener(
            move |view, open: &bool, _, cx| {
                view.menu = open.then_some(key);
                cx.notify();
            },
        ))
    }
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Dot that gives the block a color.
fn swatch(color: NoteColor, chosen: bool, act: Act, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let pal = palette(cx);
    let name = SharedString::from(color.name());
    let (width, edge) = if chosen { (2.0, pal.primary) } else { (1.0, pal.border) };
    // The outline straddles the edge of a dot of 16 points.
    let dot = div().size(pt(16.0 + width)).rounded(pt(8.0 + width)).border(pt(width)).border_color(edge);
    Press::new(("note-color", color as usize), name.clone())
        .tooltip(Some(name))
        .on_click(Some(Rc::new(move |_, window, cx| act(window, cx))))
        .render(window, cx)
        .size(pt(20.0))
        .justify_center()
        .child(dot.bg(paper(&pal, color).unwrap_or(pal.bg_elevated)))
}
