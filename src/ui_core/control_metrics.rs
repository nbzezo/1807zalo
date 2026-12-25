//! Sizes of the shared controls, in points before the user's zoom factor.

/// Height of action buttons and icon buttons.
pub const CONTROL_HEIGHT: f32 = 30.0;
pub const BUTTON_PAD_X: f32 = 12.0;
/// Segments, chips and day cells.
pub const COMPACT_HEIGHT: f32 = 26.0;
pub const SEGMENT_PAD_X: f32 = 10.0;
pub const SEGMENT_TRACK_PAD: f32 = 2.0;
pub const CHIP_PAD_X: f32 = 10.0;
pub const CHIP_DOT: f32 = 8.0;
pub const ICON_SIZE: f32 = 16.0;
/// Completion toggle of a task row.
pub const ROUND_CHECK: f32 = 18.0;
pub const PROGRESS_HEIGHT: f32 = 4.0;
pub const FILE_TILE_HEIGHT: f32 = 52.0;
/// Text and row height of the right-click menus, which are denser than popover menus.
pub const CONTEXT_MENU_TEXT: f32 = 12.5;
pub const CONTEXT_MENU_ROW: f32 = 28.0;
pub const CONTEXT_MENU_DOT_ROW: f32 = 26.0;

/// Smallest pointer target (WCAG 2.2 target size, level AA).
pub const MIN_HIT_TARGET: f32 = 24.0;
