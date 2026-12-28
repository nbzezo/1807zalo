//! Moving a block of a note by its handle: what follows the pointer and the line where it goes.

use gpui::{
    div, point, px, App, AppContext, Context, Div, DragMoveEvent, Entity, EntityId, IntoElement, ParentElement, Render,
    SharedString, Styled, Window,
};

use super::note_block_row::{GAP, GUTTER, LEVEL};
use super::note_blocks::NoteBlocks;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px};
use crate::note_blocks::{family_end, hidden};
use crate::ui_core::note_block_edit::{drop_levels, kind_icon, shown, Op};
use crate::ui_core::note_board::preview;
use crate::ui_core::type_scale::TextRole;

/// Middle of the handle, from the left of a block.
const HANDLE: f32 = 28.0;
/// Room at the edges of the visible part where the page moves on, and how far each time.
const EDGE: f32 = 28.0;
const EDGE_STEP: f32 = 12.0;
/// Longest text beside the pointer.
const CARRIED_CHARS: usize = 40;

/// A block on its way.
#[derive(Clone)]
pub(super) struct BlockDrag {
    page: EntityId,
    key: u64,
    glyph: Option<&'static str>,
    text: SharedString,
}

/// Where a dragged block goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Drop {
    pub key: u64,
    /// In front of this block, at this level.
    to: usize,
    indent: u8,
    /// Height of the line on the page.
    line: f32,
}

impl BlockDrag {
    pub(super) fn of(view: &NoteBlocks, index: usize, cx: &Context<NoteBlocks>) -> Self {
        let block = &view.blocks[index];
        let text = shown(block);
        let line = text.lines().next().unwrap_or_default();
        let text = if line.trim().is_empty() { block.kind.name().to_owned() } else { preview(line, CARRIED_CHARS) };
        Self { page: cx.entity_id(), key: view.key(index), glyph: kind_icon(block.kind), text: text.into() }
    }

    pub(super) fn card(&self, cx: &mut App) -> Entity<Self> {
        cx.new(|_| self.clone())
    }
}

impl Render for BlockDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let card = div().flex().items_center().gap(pt(8.0)).px(pt(12.0)).h(pt(32.0)).rounded(pt(8.0));
        let card = card.bg(pal.bg_elevated).border(pt(1.0)).border_color(pal.border).shadow(popup_shadow(&pal, window));
        let glyph = self.glyph.map(|glyph| icon(glyph, 14.0).text_color(pal.text_secondary));
        let card = card.role_text(TextRole::Body).text_color(pal.text_primary).whitespace_nowrap();
        div().pl(pt(14.0)).pt(pt(10.0)).child(card.children(glyph).child(self.text.clone()))
    }
}

impl NoteBlocks {
    pub(super) fn drag_over(&mut self, event: &DragMoveEvent<BlockDrag>, window: &Window, cx: &mut Context<Self>) {
        let drag = event.drag(cx);
        if drag.page != cx.entity_id() || !self.enabled {
            return;
        }
        let (key, unit, at) = (drag.key, pt_px(1.0, window), event.event.position);
        let area = event.bounds;
        let drop = if area.contains(&at) {
            self.drop_at(
                key,
                (at.x - area.left()) / unit,
                (at.y - area.top()) / unit,
                area.size.width / unit,
                window,
                cx,
            )
        } else {
            None
        };
        let view = self.scroll().bounds();
        let step = match () {
            _ if view.size.height <= px(0.0) || drop.is_none() => 0.0,
            _ if at.y < view.top() + unit * EDGE => EDGE_STEP,
            _ if at.y > view.bottom() - unit * EDGE => -EDGE_STEP,
            _ => 0.0,
        };
        if step != 0.0 {
            let offset = self.scroll().offset();
            let y = (offset.y + unit * step).min(px(0.0)).max(-self.scroll().max_offset().y);
            self.scroll().set_offset(point(offset.x, y));
        }
        if self.drop != drop || step != 0.0 {
            self.drop = drop;
            self.menu = None;
            cx.notify();
        }
    }

    /// Where the block `key` goes when it is let go at `x` and `y` of a page this wide; `None` when
    /// it stays.
    fn drop_at(&mut self, key: u64, x: f32, y: f32, page: f32, window: &Window, cx: &App) -> Option<Drop> {
        let index = self.place_of(key)?;
        let own = index..family_end(&self.blocks, index);
        let hidden = hidden(&self.blocks);
        let (mut to, mut line) = (self.blocks.len(), 0.0);
        for at in (0..self.blocks.len()).filter(|at| !hidden[*at]) {
            let height = self.height(at, page, window, cx);
            if y < line + height / 2.0 {
                to = at;
                break;
            }
            line += height + GAP;
        }
        if own.contains(&to) {
            to = own.start;
        }
        let above = (0..to).rev().find(|at| !hidden[*at] && !own.contains(at));
        let below = if to == own.start { own.end } else { to };
        let (least, most) = drop_levels(above.map(|at| &self.blocks[at]), self.blocks.get(below));
        let wanted = ((x - HANDLE) / LEVEL).round().max(0.0) as u8;
        let indent = wanted.min(most).max(least);
        let stays = (to == own.start || to == own.end) && indent == self.blocks[index].indent;
        (!stays).then_some(Drop { key, to, indent, line })
    }

    pub(super) fn drop_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drop) = self.drop.take() else { return };
        if let Some(index) = self.place_of(drop.key) {
            self.apply(Op::MoveTo { index, to: drop.to, indent: drop.indent }, window, cx);
        }
    }

    /// Line where the dragged block goes.
    pub(super) fn drop_line(&self, cx: &App) -> Option<Div> {
        let drop = self.drop?;
        let left = GUTTER + LEVEL * f32::from(drop.indent);
        let line = div().absolute().left(pt(left)).right_0().top(pt(drop.line - GAP / 2.0 - 1.5)).h(pt(3.0));
        Some(line.rounded(pt(1.5)).bg(palette(cx).primary))
    }
}
