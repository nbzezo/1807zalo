//! Application core behind the window. Nothing here may name a UI framework.

pub(crate) mod ami_stickers;
pub mod app_icon;
pub mod attachments;
pub mod cloud_items;
pub(crate) mod desktop;
pub mod drive_files;
pub mod events;
pub mod exit;
pub mod feed_lifecycle;
pub mod google_copies;
pub mod map_turns;
pub mod model;
pub mod settings;
pub mod sticker_packs;
pub(crate) mod textures;
#[cfg(target_os = "linux")]
pub mod tray;
mod waker;
#[cfg(windows)]
pub mod windows_tray;
pub mod worker;

pub use textures::{hd_cache_key, max_texture_side, set_max_texture_side, thumb_cache_key};
pub use waker::UiWaker;
