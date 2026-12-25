//! Shared controls. Each one matches its egui counterpart in `src/gui`; what `gpui-component`
//! supplies (text input, popover placement) is wrapped here so views never use it directly.

pub mod avatar;
pub mod bubble;
pub mod button;
pub mod chip;
pub mod dialog;
pub mod field;
pub mod menu;
pub mod notice;
mod paint;
pub mod poll_card;
pub mod popup;
pub(super) mod press;
pub mod segmented;
pub mod select;
pub mod tile;
pub mod toast;
pub mod toggle;
mod tooltip;
