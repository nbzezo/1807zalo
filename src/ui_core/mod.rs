//! Interface rules shared by every frontend: colors, sizes, wording and the logic behind each
//! screen. Nothing here may name a UI framework.

pub mod a11y;
pub mod appearance;
pub mod avatar;
pub mod bubble;
pub mod chat_header;
pub mod chat_rows;
pub mod control_metrics;
pub mod count_pill;
pub mod date_pick;
pub mod focus;
pub mod login;
pub mod lucide;
pub(crate) mod mention_draft;
pub mod message_kind;
pub mod navigation;
pub(crate) mod note_board;
pub mod overlay;
pub mod palette;
pub mod passcode;
pub mod poll_card;
pub mod popup_state;
pub mod scroll_motion;
pub mod settings_search;
pub mod task_board;
pub mod task_quick_add;
pub mod thread_row;
pub(crate) mod thread_visibility;
pub mod title_bar;
pub mod toast;
pub mod tokens;
pub mod type_scale;
pub mod workspace_layout;
