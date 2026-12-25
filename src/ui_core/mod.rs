//! Interface rules shared by every frontend: colors, sizes, wording and the logic behind each
//! screen. Nothing here may name a UI framework.

pub mod a11y;
pub mod appearance;
pub mod date_pick;
pub mod focus;
pub(crate) mod mention_draft;
pub mod navigation;
pub(crate) mod note_board;
pub mod overlay;
pub mod palette;
pub mod popup_state;
pub mod scroll_motion;
pub mod settings_search;
pub mod task_board;
pub mod task_quick_add;
pub(crate) mod thread_visibility;
pub mod toast;
pub mod tokens;
pub mod type_scale;
