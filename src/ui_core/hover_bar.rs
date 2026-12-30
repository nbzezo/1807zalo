//! The bar of quick actions beside the message under the pointer, and the reactions it opens.

use crate::chat::{is_vanished_message, ChatMessage};
use crate::ui_core::message_menu::{MORE_REACTIONS, REACTION_LIST};

/// Whether the bar of quick actions shows beside a message that `photos` were sent with.
pub fn has_hover_bar(msg: &ChatMessage, photos: usize) -> bool {
    !is_vanished_message(msg) && photos < 2
}

/// A rectangle in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Area {
    pub fn sized(left: f32, top: f32, width: f32, height: f32) -> Self {
        Self { left, top, right: left + width, bottom: top + height }
    }

    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }

    pub fn grown(self, by: f32) -> Self {
        Self { left: self.left - by, top: self.top - by, right: self.right + by, bottom: self.bottom + by }
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        (self.left..=self.right).contains(&x) && (self.top..=self.bottom).contains(&y)
    }
}

/// Size of the bar of quick actions.
pub const HOVER_BAR: (f32, f32) = (119.0, 28.0);

/// Place of the bar beside `bubble`, or above its right end without room there. `view`: the
/// messages on screen.
pub fn hover_bar_place(bubble: Area, view: Area, outgoing: bool) -> Area {
    const SIDE_GAP: f32 = 6.0;
    let (width, height) = HOVER_BAR;
    let leftmost = view.left + 8.0;
    let rightmost = (view.right - width - 8.0).max(leftmost);
    let highest = view.top + 4.0;
    let lowest = (view.bottom - height - 4.0).max(highest);
    let middle = ((bubble.top + bubble.bottom - height) * 0.5).clamp(highest, lowest);
    let (x, y) = if outgoing && bubble.left - SIDE_GAP - width >= leftmost {
        (bubble.left - SIDE_GAP - width, middle)
    } else if !outgoing && bubble.right + SIDE_GAP + width <= view.right - 8.0 {
        (bubble.right + SIDE_GAP, middle)
    } else {
        let above = bubble.top >= height + 6.0;
        let y = if above { bubble.top - height - 4.0 } else { bubble.top + 6.0 };
        ((bubble.right - width).clamp(leftmost, rightmost), y.clamp(highest, lowest))
    };
    Area::sized(x, y, width, height)
}

/// Side of a quick reaction in the picker, and the room between two.
pub const PICKER_CELL: f32 = 36.0;
pub const PICKER_CELL_GAP: f32 = 2.0;
/// Room around the reactions.
pub const PICKER_PAD: (f32, f32) = (6.0, 4.0);
pub const PICKER_MORE_COLUMNS: usize = 9;
pub const PICKER_MORE_CELL_H: f32 = 30.0;
/// Space with the divider between the quick row and the further reactions.
pub const PICKER_DIVIDER: f32 = 9.0;
/// The pointer may stray this far outside the picker before it closes.
pub const PICKER_SLACK: f32 = 18.0;

/// Reactions offered while the pointer rests on the heart: the quick row, plus more after "+".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickerPlace {
    pub area: Area,
    pub quick_top: f32,
    pub more_top: f32,
}

impl PickerPlace {
    /// The quick row always touches the bar and the rest opens away from it, so "+" stays under
    /// the pointer. The side is picked for the expanded height so it never flips.
    pub fn new(bar: Area, view: Area, expanded: bool) -> Self {
        let columns = REACTION_LIST.len() as f32 + 1.0;
        let width = columns * PICKER_CELL + (columns - 1.0) * PICKER_CELL_GAP + PICKER_PAD.0 * 2.0;
        let quick_h = PICKER_CELL + PICKER_PAD.1 * 2.0;
        let rows = MORE_REACTIONS.len().div_ceil(PICKER_MORE_COLUMNS) as f32;
        let more_h = PICKER_DIVIDER + rows * PICKER_MORE_CELL_H;
        let height = quick_h + if expanded { more_h } else { 0.0 };
        let gap = 4.0;
        let room_above = bar.top - view.top;
        let room_below = view.bottom - bar.bottom;
        let above = room_above >= quick_h + more_h + gap || room_above >= room_below;
        let left = (bar.left - 8.0).min(view.right - 8.0 - width).max(view.left + 8.0);
        let top = if above { bar.top - gap - height } else { bar.bottom + gap };
        let area = Area::sized(left, top, width, height);
        let (quick_top, more_top) = if above {
            (area.bottom - PICKER_PAD.1 - PICKER_CELL, area.top + PICKER_PAD.1)
        } else {
            let quick = area.top + PICKER_PAD.1;
            (quick, quick + PICKER_CELL + PICKER_DIVIDER)
        };
        Self { area, quick_top, more_top }
    }

    pub fn quick_cell(&self, column: usize) -> Area {
        let x = self.area.left + PICKER_PAD.0 + column as f32 * (PICKER_CELL + PICKER_CELL_GAP);
        Area::sized(x, self.quick_top, PICKER_CELL, PICKER_CELL)
    }

    pub fn more_cell(&self, i: usize) -> Area {
        let width = (self.area.width() - PICKER_PAD.0 * 2.0) / PICKER_MORE_COLUMNS as f32;
        let (row, column) = (i / PICKER_MORE_COLUMNS, i % PICKER_MORE_COLUMNS);
        let left = self.area.left + PICKER_PAD.0 + column as f32 * width;
        Area::sized(left, self.more_top + row as f32 * PICKER_MORE_CELL_H, width, PICKER_MORE_CELL_H)
    }

    /// Height of the line between the quick reactions and the further ones.
    pub fn divider(&self) -> f32 {
        self.quick_top.max(self.more_top) - PICKER_DIVIDER * 0.5
    }
}

/// A message on screen that can have the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Bubble<K> {
    pub key: K,
    pub area: Area,
    pub outgoing: bool,
}

/// The bar on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct HoverBar<K> {
    pub bubble: Bubble<K>,
    /// The reactions are open, and whether all of them are shown.
    pub picker: Option<bool>,
}

impl<K: Clone + PartialEq> HoverBar<K> {
    pub fn place(&self, view: Area) -> Area {
        hover_bar_place(self.bubble.area, view, self.bubble.outgoing)
    }

    pub fn picker_place(&self, view: Area) -> Option<PickerPlace> {
        self.picker.map(|expanded| PickerPlace::new(self.place(view), view, expanded))
    }

    /// The bar after the pointer moved or `bubbles` did. `now`: the bar until then.
    pub fn follow(now: Option<&Self>, pointer: (f32, f32), view: Area, bubbles: &[Bubble<K>]) -> Option<Self> {
        // The bar floats over the previous message, so the one it belongs to keeps it.
        let current = now.and_then(|now| {
            let bubble = bubbles.iter().find(|bubble| bubble.key == now.bubble.key)?.clone();
            Some(Self { bubble, picker: now.picker })
        });
        let under = |bubble: &&Bubble<K>| bubble.area.grown(4.0).contains(pointer);
        let new = || bubbles.iter().find(under).map(|bubble| Self { bubble: bubble.clone(), picker: None });
        let Some(mut current) = current else { return new() };
        let bar = current.place(view);
        let in_picker =
            current.picker_place(view).is_some_and(|picker| picker.area.grown(PICKER_SLACK).contains(pointer));
        // On the way from the heart to a reaction the pointer often crosses the rest of the bar.
        let on_way = current.picker.is_some() && bar.grown(BAR_SLACK).contains(pointer);
        let stays = in_picker || bar.grown(ZONE).contains(pointer) || under(&&current.bubble);
        if !stays {
            if let Some(new) = new() {
                return Some(new);
            }
            if !current.bubble.area.union(bar).grown(ZONE).contains(pointer) {
                return None;
            }
        }
        let on_heart = Area::sized(bar.left + BAR_PAD.0, bar.top + BAR_PAD.1, BAR_BUTTON, BAR_BUTTON).contains(pointer);
        current.picker = (on_heart || in_picker || on_way).then_some(current.picker.unwrap_or(false));
        Some(current)
    }
}

/// The pointer may stray this far from the message and its bar before the bar goes.
const ZONE: f32 = 10.0;
/// How far from the bar the open reactions stay.
const BAR_SLACK: f32 = 4.0;
/// Room around the buttons of the bar, and their size and distance.
pub const BAR_PAD: (f32, f32) = (5.0, 2.0);
pub const BAR_BUTTON: f32 = 24.0;
pub const BAR_GAP: f32 = 3.0;
