//! Largest image side the running frontend can show, for decoding on background threads.

use std::sync::atomic::{AtomicU32, Ordering};

/// Until the frontend reports its real limit, assume what every supported GPU can hold.
static MAX_SIDE: AtomicU32 = AtomicU32::new(2048);

/// Called by the frontend once it knows what its renderer supports.
pub fn set_max_texture_side(side: usize) {
    MAX_SIDE.store(u32::try_from(side).unwrap_or(u32::MAX), Ordering::Relaxed);
}

pub fn max_texture_side() -> u32 {
    MAX_SIDE.load(Ordering::Relaxed)
}
