//! In-chat search over the conversation's stored history (wave 4c.3).
//!
//! The chat view filters the messages in RAM at once. When typing pauses, a background
//! thread also walks the conversation's stored rows newest first, in keyset pages, and matches
//! each row with the same [`VnQuery`] the RAM filter uses (decision D1): results are the same
//! as in RAM, including sender names, folded diacritics and one- or two-character queries.
//! A request stops after [`BATCH_HITS`] hits or [`ROW_BUDGET`] rows; "Tìm tiếp tin cũ hơn"
//! continues from where it stopped. Hits of messages already in RAM are left to the chat view,
//! so each message is listed once.
//!
//! With the starred filter, stored rows count as starred when they are in `saved_items`, which
//! every star toggle writes since wave A2. The `is_starred` flag in `raw_json` is not read for
//! rows outside RAM: it is rewritten only when the thread is persisted, so it can lag behind an
//! unstar.

use std::collections::HashSet;

use rusqlite::params;

use crate::chat::ChatMessage;
use crate::store::{HistoryCursor, MessageStore};
use crate::vn_search::VnQuery;

/// Hits per request.
pub const BATCH_HITS: usize = 50;
/// Rows per SQLite read.
pub const PAGE_ROWS: usize = 2_000;
/// Rows one request examines before it reports how far it got.
pub const ROW_BUDGET: usize = 20_000;

/// Dated rows of `?1` strictly below `(?2, ?3)`, newest first, without `raw_json`.
pub const SEARCH_PAGE_SQL: &str = "SELECT msg_id, COALESCE(cli_msg_id, ''), COALESCE(sender_name, ''), COALESCE(text, ''), COALESCE(ts, 0), rowid
     FROM messages WHERE thread_id = ?1 AND ts > 0 AND (ts, rowid) < (?2, ?3)
     ORDER BY ts DESC, rowid DESC LIMIT ?4";

/// Rows of `?1` without a usable time, examined once with the first page.
pub const SEARCH_UNDATED_SQL: &str = "SELECT msg_id, COALESCE(cli_msg_id, ''), COALESCE(sender_name, ''), COALESCE(text, ''), COALESCE(ts, 0), rowid
     FROM messages WHERE thread_id = ?1 AND ts IS NULL
     UNION ALL SELECT msg_id, COALESCE(cli_msg_id, ''), COALESCE(sender_name, ''), COALESCE(text, ''), COALESCE(ts, 0), rowid
     FROM messages WHERE thread_id = ?1 AND ts <= 0";

/// Saved (starred) stored rows of `?1`, newest first.
pub const SEARCH_STARRED_SQL: &str = "SELECT m.msg_id, COALESCE(m.cli_msg_id, ''), COALESCE(m.sender_name, ''), COALESCE(m.text, ''), COALESCE(m.ts, 0), m.rowid
     FROM saved_items s JOIN messages m ON m.msg_id = s.msg_id
     WHERE m.thread_id = ?1
     ORDER BY m.ts DESC, m.rowid DESC";

/// One stored message that matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredHit {
    pub msg_id: String,
    pub cli_msg_id: String,
    pub sender: String,
    pub text: String,
    pub ts: i64,
}

impl StoredHit {
    /// The hit in one line of the list under the search bar.
    pub fn line(&self) -> String {
        const SNIPPET_CHARS: usize = 120;
        let when = crate::clock::local_datetime(self.ts);
        let when = when.map(|d| d.format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default();
        let snippet: String = self.text.replace('\n', " ").chars().take(SNIPPET_CHARS).collect();
        if self.sender.is_empty() {
            format!("{when} · {snippet}")
        } else {
            format!("{when} · {}: {snippet}", self.sender)
        }
    }
}

/// What one request found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanBatch {
    /// Newest first.
    pub hits: Vec<StoredHit>,
    /// Where the next request continues; `None` once `reached_start`.
    pub next: Option<HistoryCursor>,
    pub reached_start: bool,
    pub scanned_rows: usize,
    /// Time of the oldest dated row examined.
    pub oldest_ts: Option<i64>,
}

fn map_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(StoredHit, i64)> {
    Ok((
        StoredHit {
            msg_id: r.get(0)?,
            cli_msg_id: r.get(1)?,
            sender: r.get(2)?,
            text: r.get(3)?,
            ts: r.get(4)?,
        },
        r.get(5)?,
    ))
}

fn matches(query: &mut VnQuery, hit: &StoredHit) -> bool {
    query.is_empty() || query.matches(&hit.text) || query.matches(&hit.sender)
}

/// Search with the default batch and budget; see [`scan_with`].
///
/// # Errors
/// Returns an error if a SQLite query fails.
pub fn scan(
    store: &MessageStore,
    thread_id: &str,
    query: &str,
    starred_only: bool,
    from: Option<HistoryCursor>,
) -> anyhow::Result<ScanBatch> {
    scan_with(store, thread_id, query, starred_only, from, BATCH_HITS, ROW_BUDGET)
}

/// Walk `thread_id`'s stored rows below `from` (`None`: from the newest) and collect up to
/// `batch` hits, examining at most about `budget` rows. The starred filter reads the saved
/// rows of the thread in one query instead and always reaches the start.
///
/// # Errors
/// Returns an error if a SQLite query fails.
pub fn scan_with(
    store: &MessageStore,
    thread_id: &str,
    query: &str,
    starred_only: bool,
    from: Option<HistoryCursor>,
    batch: usize,
    budget: usize,
) -> anyhow::Result<ScanBatch> {
    let mut query = VnQuery::new(query.trim());
    let mut out = ScanBatch::default();
    if starred_only {
        let mut stmt = store.conn.prepare_cached(SEARCH_STARRED_SQL)?;
        for row in stmt.query_map(params![thread_id], map_row)? {
            let (hit, _) = row?;
            out.scanned_rows += 1;
            if matches(&mut query, &hit) {
                out.hits.push(hit);
            }
        }
        out.reached_start = true;
        out.oldest_ts = out.hits.iter().map(|h| h.ts).filter(|&ts| ts > 0).min();
        return Ok(out);
    }
    let batch = batch.max(1);
    let mut cursor = from.unwrap_or(HistoryCursor {
        ts: i64::MAX,
        rowid: i64::MAX,
    });
    let page_rows = i64::try_from(PAGE_ROWS.min(budget.max(1))).unwrap_or(i64::MAX);
    let mut stmt = store.conn.prepare_cached(SEARCH_PAGE_SQL)?;
    loop {
        let rows = stmt
            .query_map(params![thread_id, cursor.ts, cursor.rowid, page_rows], map_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let page_len = rows.len();
        for (hit, rowid) in rows {
            cursor = HistoryCursor { ts: hit.ts, rowid };
            out.scanned_rows += 1;
            out.oldest_ts = Some(hit.ts);
            if matches(&mut query, &hit) {
                out.hits.push(hit);
                if out.hits.len() >= batch {
                    out.next = Some(cursor);
                    return Ok(out);
                }
            }
        }
        if i64::try_from(page_len).unwrap_or(i64::MAX) < page_rows {
            break;
        }
        if out.scanned_rows >= budget {
            out.next = Some(cursor);
            return Ok(out);
        }
    }
    let mut undated = store.conn.prepare_cached(SEARCH_UNDATED_SQL)?;
    for row in undated.query_map(params![thread_id], map_row)? {
        let (hit, _) = row?;
        out.scanned_rows += 1;
        if matches(&mut query, &hit) {
            out.hits.push(hit);
        }
    }
    out.reached_start = true;
    Ok(out)
}

/// Scan the stored messages `request` asks for, off the UI thread. `None` when they cannot be read.
pub fn run(request: &DbSearchRequest) -> Option<ScanBatch> {
    let SearchKey { account, thread_id, query, starred_only } = &request.key;
    let batch = MessageStore::open_no_migrate(&crate::store::db_path_for_account(account))
        .and_then(|store| scan(&store, thread_id, query, *starred_only, request.from));
    batch.map_err(|e| crate::logger::log_error("in_chat_db_search", &format!("scan failed: {e}"))).ok()
}

/// Ids a RAM message answers to: its id, storage id and client id.
pub fn ram_ids(messages: &[ChatMessage]) -> HashSet<&str> {
    let mut ids = HashSet::with_capacity(messages.len() * 2);
    for m in messages {
        for id in [m.id.as_str(), m.storage_message_id(), m.client_message_id.as_str()] {
            if !id.is_empty() {
                ids.insert(id);
            }
        }
    }
    ids
}

/// Whether a stored hit is a message the RAM list already holds.
pub fn hit_in_ram(hit: &StoredHit, ids: &HashSet<&str>) -> bool {
    let echo = hit.msg_id.strip_prefix("out_");
    ids.contains(hit.msg_id.as_str())
        || (!hit.cli_msg_id.is_empty() && ids.contains(hit.cli_msg_id.as_str()))
        || echo.is_some_and(|id| ids.contains(id))
}

/// What a search is about. A change of any part starts a new search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchKey {
    pub account: String,
    pub thread_id: String,
    /// Trimmed query; empty with the starred filter alone.
    pub query: String,
    pub starred_only: bool,
}

impl SearchKey {
    /// The key while the view filters, or `None` when it shows the newest messages.
    pub fn filtering(account: &str, thread_id: &str, raw_query: &str, starred_only: bool) -> Option<Self> {
        let query = raw_query.trim();
        (starred_only || !query.is_empty()).then(|| Self {
            account: account.to_string(),
            thread_id: thread_id.to_string(),
            query: query.to_string(),
            starred_only,
        })
    }

    fn debounce_text(&self) -> String {
        format!(
            "{}\u{1}{}\u{1}{}\u{1}{}",
            self.account, self.thread_id, self.starred_only, self.query
        )
    }
}

/// One request to the background scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbSearchRequest {
    pub key: SearchKey,
    pub epoch: u64,
    pub sequence: u64,
    pub from: Option<HistoryCursor>,
}

/// GUI-side state of the stored-history search for the open conversation.
#[derive(Debug, Default)]
pub struct InChatDbSearch {
    debounce: crate::message_search::MessageSearch,
    key: Option<SearchKey>,
    epoch: u64,
    sequence: u64,
    in_flight: Option<u64>,
    hits: Vec<StoredHit>,
    seen: HashSet<String>,
    next: Option<HistoryCursor>,
    reached_start: bool,
    oldest_ts: Option<i64>,
    failed: bool,
    outside: Vec<StoredHit>,
    outside_key: Option<(u64, usize)>,
}

impl InChatDbSearch {
    /// Follow the view's filter each frame (`now` in seconds). Returns the first request of a
    /// search once typing has paused for [`crate::message_search::DEBOUNCE_SECS`].
    pub fn observe(&mut self, key: Option<SearchKey>, epoch: u64, now: f64) -> Option<DbSearchRequest> {
        if key != self.key || epoch != self.epoch {
            self.reset();
            self.key = key;
            self.epoch = epoch;
        }
        let key = self.key.clone()?;
        if !self.debounce.settle(&key.debounce_text(), now) {
            return None;
        }
        self.debounce.take_request()?;
        Some(self.request(None))
    }

    /// Seconds until a pending search may start.
    pub fn wait_left(&self, now: f64) -> f64 {
        self.debounce.wait_left(now)
    }

    /// Continue below where the last request stopped ("Tìm tiếp tin cũ hơn").
    pub fn more(&mut self) -> Option<DbSearchRequest> {
        if self.key.is_none() || self.in_flight.is_some() || self.reached_start {
            return None;
        }
        let from = self.next?;
        Some(self.request(Some(from)))
    }

    fn request(&mut self, from: Option<HistoryCursor>) -> DbSearchRequest {
        self.sequence = self.sequence.wrapping_add(1);
        self.in_flight = Some(self.sequence);
        self.failed = false;
        DbSearchRequest {
            key: self.key.clone().unwrap_or(SearchKey {
                account: String::new(),
                thread_id: String::new(),
                query: String::new(),
                starred_only: false,
            }),
            epoch: self.epoch,
            sequence: self.sequence,
            from,
        }
    }

    fn reset(&mut self) {
        self.debounce = Default::default();
        self.in_flight = None;
        self.hits.clear();
        self.seen.clear();
        self.next = None;
        self.reached_start = false;
        self.oldest_ts = None;
        self.failed = false;
        self.outside.clear();
        self.outside_key = None;
    }

    /// Keep a reply if it answers the request in flight for the current search.
    pub fn accept(&mut self, request: &DbSearchRequest, batch: Option<ScanBatch>) -> bool {
        if self.in_flight != Some(request.sequence)
            || self.key.as_ref() != Some(&request.key)
            || self.epoch != request.epoch
        {
            return false;
        }
        self.in_flight = None;
        let Some(batch) = batch else {
            self.failed = true;
            return true;
        };
        for hit in batch.hits {
            if self.seen.insert(hit.msg_id.clone()) {
                self.hits.push(hit);
            }
        }
        self.next = batch.next;
        self.reached_start = batch.reached_start;
        if batch.oldest_ts.is_some() {
            self.oldest_ts = batch.oldest_ts;
        }
        self.outside_key = None;
        true
    }

    /// Stored hits of messages not in RAM, newest first, kept until the hits or the RAM
    /// version change.
    pub fn outside_ram(&mut self, version: u64, messages: &[ChatMessage]) -> &[StoredHit] {
        let key = (version, self.hits.len());
        if self.outside_key != Some(key) {
            let ids = ram_ids(messages);
            self.outside = self.hits.iter().filter(|h| !hit_in_ram(h, &ids)).cloned().collect();
            self.outside_key = Some(key);
        }
        &self.outside
    }

    /// What [`Self::outside_ram`] last returned.
    pub fn outside(&self) -> &[StoredHit] {
        &self.outside
    }

    /// Line above the stored hits, or `None` when there is nothing to tell. `ram_count`: matching
    /// messages in RAM.
    pub fn status(&self, ram_count: usize) -> Option<String> {
        self.key.as_ref()?;
        let stored = self.outside.len();
        if self.is_searching() {
            return Some("Đang tìm trong tin nhắn đã lưu trên máy…".to_owned());
        }
        if self.failed {
            return Some("Không đọc được tin nhắn đã lưu trên máy.".to_owned());
        }
        progress_line(self.oldest_ts, self.reached_start, ram_count + stored)
            .or_else(|| (stored > 0).then(|| format!("{stored} kết quả cũ hơn trong tin nhắn đã lưu")))
    }

    pub fn is_searching(&self) -> bool {
        self.in_flight.is_some()
    }

    pub fn can_continue(&self) -> bool {
        self.key.is_some() && !self.reached_start && self.next.is_some() && self.in_flight.is_none()
    }

    pub fn reached_start(&self) -> bool {
        self.reached_start
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Time of the oldest stored row examined so far.
    pub fn oldest_ts(&self) -> Option<i64> {
        self.oldest_ts
    }
}

/// Progress line under the search bar: "Đã tìm tới ngày dd/mm/yyyy — N kết quả" while older
/// rows remain, `None` once the whole history was searched.
pub fn progress_line(oldest_ts: Option<i64>, reached_start: bool, total: usize) -> Option<String> {
    if reached_start {
        return None;
    }
    let date = crate::clock::local_datetime(oldest_ts?)?;
    Some(format!(
        "Đã tìm tới ngày {} — {total} kết quả",
        date.format("%d/%m/%Y")
    ))
}
