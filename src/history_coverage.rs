//! Which stored rows of a conversation the GUI still holds, as seen by the history worker.
//!
//! The worker's keyset cursor (wave 4c.1) assumes the GUI holds every stored row at or above
//! it. That stays true while the GUI only ever adds rows. When the GUI drops rows the worker
//! did not account for (a window trim, a cleared history) or adds a block outside the walk (a
//! jump to an old message, wave 4c.2), it records a new coverage generation here. The worker
//! reads the generation when it plans a read and trusts a cursor only if the generation is
//! still the one it saw when it set that cursor; otherwise it re-reads a window, which
//! restarts the cursor from rows it just delivered.
//!
//! Generations come from one global counter, so two values are equal only if nothing changed
//! in between, and never need resetting. Thread ids are per account; the worker keys its
//! cursors by account epoch too.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn generations() -> &'static Mutex<HashMap<String, u64>> {
    static GENERATIONS: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    GENERATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Current coverage generation of `thread_id`; `0` until the GUI first changes it.
pub fn generation(thread_id: &str) -> u64 {
    generations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(thread_id)
        .copied()
        .unwrap_or(0)
}

/// Record that the GUI's rows of `thread_id` changed outside the worker's cursor walk.
/// Returns the new generation.
pub fn note_changed(thread_id: &str) -> u64 {
    let next = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
    generations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(thread_id.to_string(), next);
    next
}
