//! Message search for the thread list: waits until typing pauses, then asks SQLite off the UI
//! thread. The thread list itself keeps filtering by name on every change.

/// Pause in typing before the message search starts.
pub const DEBOUNCE_SECS: f64 = 0.25;
/// Message hits shown under the thread list.
pub const MAX_HITS: usize = 25;

/// One message found in SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbHit {
    pub thread_id: String,
    pub text: String,
    pub ts: i64,
}

/// Query typed in the thread-list search box and the SQLite results for it.
#[derive(Debug, Default)]
pub struct MessageSearch {
    query: String,
    changed_at: f64,
    requested: Option<String>,
    results: Option<(String, Vec<DbHit>)>,
    version: u64,
}

impl MessageSearch {
    /// Record the query shown this frame (`now` in seconds). Returns `true` once it has not
    /// changed for [`DEBOUNCE_SECS`].
    pub fn settle(&mut self, query: &str, now: f64) -> bool {
        if query != self.query {
            self.query = query.to_string();
            self.changed_at = now;
            self.requested = None;
        }
        self.wait_left(now) <= 0.0
    }

    /// Seconds until [`Self::settle`] returns `true`.
    pub fn wait_left(&self, now: f64) -> f64 {
        (self.changed_at + DEBOUNCE_SECS - now).max(0.0)
    }

    /// The query to search in SQLite now, once per settled query.
    pub fn take_request(&mut self) -> Option<String> {
        if self.query.is_empty() || self.requested.as_deref() == Some(self.query.as_str()) {
            return None;
        }
        self.requested = Some(self.query.clone());
        Some(self.query.clone())
    }

    /// Keep results that still match the query in the box. Returns `true` when kept.
    pub fn accept(&mut self, query: String, hits: Vec<DbHit>) -> bool {
        if query != self.query {
            return false;
        }
        self.results = Some((query, hits));
        self.version += 1;
        true
    }

    /// SQLite results for the current query; empty while they are pending.
    pub fn db_hits(&self) -> &[DbHit] {
        match &self.results {
            Some((query, hits)) if *query == self.query => hits,
            _ => &[],
        }
    }

    /// Changes each time new results are kept, so a cached list knows to rebuild.
    pub fn version(&self) -> u64 {
        self.version
    }
}

/// Add SQLite hits after the in-memory ones: skip texts already listed and threads that
/// `thread_of` does not show, and stop at [`MAX_HITS`].
pub fn append_db_hits<T>(
    hits: &mut Vec<T>,
    db: &[DbHit],
    listed_text: impl Fn(&T) -> &str,
    mut thread_of: impl FnMut(&DbHit) -> Option<T>,
) {
    for hit in db {
        if hits.len() >= MAX_HITS {
            break;
        }
        if hits.iter().any(|h| listed_text(h) == hit.text) {
            continue;
        }
        if let Some(row) = thread_of(hit) {
            hits.push(row);
        }
    }
}
