//! Measures and marks of the "Kho" library.

use super::tokens::Rgb;

pub const SIDE_WIDTH: f32 = 220.0;
/// Below this width the folder column becomes a menu above the list.
pub const NARROW_WIDTH: f32 = 640.0;
pub const ROW_HEIGHT: f32 = 60.0;
pub const DAY_HEIGHT: f32 = 34.0;
pub const FOOTER_HEIGHT: f32 = 76.0;
pub const CELL_THUMB_HEIGHT: f32 = 112.0;
pub const CELL_HEIGHT: f32 = CELL_THUMB_HEIGHT + 44.0;
pub const CELL_GAP: f32 = 12.0;
const CELL_MIN_WIDTH: f32 = 150.0;
pub const THUMB: f32 = 44.0;
pub const SELECTION_BAR: f32 = 44.0;
pub const CHECK: f32 = 18.0;
/// Width of the menus of an item and of a folder.
pub const MENU_WIDTH: f32 = 220.0;
/// Tallest list of folders in a menu.
pub const MENU_FOLDERS: f32 = 260.0;

/// What stands for an item without a picture.
pub struct Mark {
    /// `None`: the color of the app.
    pub color: Option<Rgb>,
    pub text: &'static str,
    pub is_icon: bool,
}

/// Pictures side by side in a grid of this width, and the width of one.
pub fn grid(width: f32) -> (usize, f32) {
    let columns = (((width + CELL_GAP) / (CELL_MIN_WIDTH + CELL_GAP)).floor() as usize).max(1);
    (columns, (width - CELL_GAP * (columns - 1) as f32) / columns as f32)
}
