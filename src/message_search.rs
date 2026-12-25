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
    /// Message id, so a click opens that message; empty when unknown.
    pub msg_id: String,
    pub text: String,
    pub ts: i64,
}

/// What the SQLite search shows for the query in the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchState {
    /// Nothing to search.
    Idle,
    /// Waiting for typing to pause or for SQLite.
    Pending,
    /// SQLite answered (possibly with no hit).
    Ready,
    /// SQLite could not be read; results may be missing.
    Failed,
}

/// Query typed in the thread-list search box and the SQLite results for it.
#[derive(Debug, Default)]
pub struct MessageSearch {
    query: String,
    changed_at: f64,
    requested: Option<String>,
    results: Option<(String, Vec<DbHit>)>,
    failed: Option<String>,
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
        self.failed = None;
        self.version += 1;
        true
    }

    /// Record that reading SQLite failed for `query`. Returns `true` when it is the current query.
    pub fn fail(&mut self, query: String) -> bool {
        if query != self.query {
            return false;
        }
        self.results = None;
        self.failed = Some(query);
        self.version += 1;
        true
    }

    /// Outcome of the SQLite search for the current query.
    pub fn state(&self) -> SearchState {
        if self.query.is_empty() {
            SearchState::Idle
        } else if self.results.as_ref().is_some_and(|(q, _)| *q == self.query) {
            SearchState::Ready
        } else if self.failed.as_deref() == Some(self.query.as_str()) {
            SearchState::Failed
        } else {
            SearchState::Pending
        }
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

/// Search the stored messages of account `uin`.
///
/// # Errors
/// Returns the text of the SQLite error.
pub fn search_store(uin: &str, query: &str) -> Result<Vec<DbHit>, String> {
    let parsed = crate::store::parse_search_query(query);
    let hit = |m: crate::store::StoredMessage| DbHit { thread_id: m.thread_id, msg_id: m.msg_id, text: m.text, ts: m.ts };
    crate::store::MessageStore::open_no_migrate(&crate::store::db_path_for_account(uin))
        .and_then(|store| store.search_messages_advanced(&parsed, MAX_HITS))
        .map(|rows| rows.into_iter().map(hit).collect())
        .map_err(|e| e.to_string())
}

/// Whether a listed row `(thread_id, msg_id, text)` is the message `hit`: same thread and id,
/// or same thread and text when either id is unknown. Equal texts in two threads are two hits.
pub fn same_message(listed: (&str, &str, &str), hit: &DbHit) -> bool {
    let (thread_id, msg_id, text) = listed;
    if thread_id != hit.thread_id {
        return false;
    }
    if msg_id.is_empty() || hit.msg_id.is_empty() {
        text == hit.text
    } else {
        msg_id == hit.msg_id
    }
}

/// Add SQLite hits after the in-memory ones: skip messages already listed (see
/// [`same_message`]) and threads that `thread_of` does not show, and stop at [`MAX_HITS`].
pub fn append_db_hits<T>(
    hits: &mut Vec<T>,
    db: &[DbHit],
    listed: impl Fn(&T) -> (&str, &str, &str),
    mut thread_of: impl FnMut(&DbHit) -> Option<T>,
) {
    for hit in db {
        if hits.len() >= MAX_HITS {
            break;
        }
        if hits.iter().any(|h| same_message(listed(h), hit)) {
            continue;
        }
        if let Some(row) = thread_of(hit) {
            hits.push(row);
        }
    }
}
