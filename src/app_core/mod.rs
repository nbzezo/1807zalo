//! Application core shared by every frontend. Nothing here may name a UI framework.

mod texture_limit;
mod waker;

pub use texture_limit::{max_texture_side, set_max_texture_side};
pub use waker::UiWaker;
