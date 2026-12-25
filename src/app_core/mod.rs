//! Application core shared by every frontend. Nothing here may name a UI framework.

pub(crate) mod ami_stickers;
pub(crate) mod attachments;
pub mod cloud_items;
pub(crate) mod desktop;
pub(crate) mod drive_files;
pub mod events;
pub(crate) mod feed_lifecycle;
pub mod settings;
pub(crate) mod textures;
mod waker;
pub mod worker;

pub use textures::{hd_cache_key, max_texture_side, set_max_texture_side, thumb_cache_key};
pub use waker::UiWaker;
