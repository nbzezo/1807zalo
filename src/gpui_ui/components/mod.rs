//! Shared controls. Each one matches its egui counterpart in `src/gui`; what `gpui-component`
//! supplies (text input, popover placement) is wrapped here so views never use it directly.

pub mod avatar;
pub mod bubble;
pub mod button;
pub(super) mod check_box;
pub mod chip;
pub mod color_button;
pub mod context_menu;
pub mod date_editor;
pub mod detail_pane;
pub mod dialog;
pub mod drop_card;
pub mod field;
pub mod floating_window;
pub mod form_button;
pub mod menu;
pub mod notice;
pub mod pager;
pub(super) mod paint;
pub mod passcode;
pub mod poll_card;
pub mod popup;
pub(super) mod press;
pub(super) mod search_box;
pub mod segmented;
pub mod select;
pub mod slider;
pub mod split_button;
pub mod tab_bar;
pub mod tile;
pub mod toast;
pub mod toggle;
pub(in crate::gpui_ui) mod tooltip;
