//! In-chat search and starred filter, computed once per data change instead of every frame.
//!
//! The chat view and the search bar's result count read the same cached list, keyed by
//! account, conversation, query, starred flag and the data version from
//! [`crate::thread_version`]. Without a filter the view draws the newest messages straight
//! from the message list ([`VisibleRows::Tail`]), with no list of indices.

use crate::chat::ChatMessage;
use crate::vn_search::VnQuery;

/// Indices of `messages` shown by the filter: starred only (when asked) and matching `query`
/// in the text or the sender name.
pub fn filter_indices(messages: &[ChatMessage], query: &mut VnQuery, starred_only: bool) -> Vec<usize> {
    messages
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            (!starred_only || m.is_starred)
                && (query.is_empty() || query.matches(&m.text) || query.matches(&m.sender))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The filter the way the chat view ran it before the cache: two new strings per text.
/// Debug builds compare the cached list with it now and then.
pub fn filter_indices_reference(messages: &[ChatMessage], raw_query: &str, starred_only: bool) -> Vec<usize> {
    let lower = raw_query.trim().to_lowercase();
    let folded = crate::vn_search::fold_vn_search(&lower);
    messages
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            (!starred_only || m.is_starred)
                && (lower.is_empty()
                    || crate::vn_search::matches_vn_query(&m.text, &lower, &folded)
                    || crate::vn_search::matches_vn_query(&m.sender, &lower, &folded))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Whether the view shows a filtered list rather than the newest messages.
pub fn is_filtering(raw_query: &str, starred_only: bool) -> bool {
    starred_only || !raw_query.trim().is_empty()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FilterKey {
    account: String,
    thread: String,
    query: String,
    starred_only: bool,
    version: u64,
}

impl FilterKey {
    fn matches(&self, account: &str, thread: &str, query: &str, starred_only: bool, version: u64) -> bool {
        self.version == version
            && self.starred_only == starred_only
            && self.query == query
            && self.thread == thread
            && self.account == account
    }
}

/// The last filter result, reused while its key holds.
#[derive(Debug, Default)]
pub struct FilterCache {
    key: Option<FilterKey>,
    indices: Vec<usize>,
    computed: u64,
}

impl FilterCache {
    /// Indices of the messages passing the filter, recomputed only when the account,
    /// conversation, trimmed query, starred flag or data version changed.
    pub fn indices(
        &mut self,
        account: &str,
        thread: &str,
        raw_query: &str,
        starred_only: bool,
        version: u64,
        messages: &[ChatMessage],
    ) -> &[usize] {
        let query = raw_query.trim();
        let fresh = self
            .key
            .as_ref()
            .is_some_and(|key| key.matches(account, thread, query, starred_only, version));
        if !fresh {
            self.indices = filter_indices(messages, &mut VnQuery::new(query), starred_only);
            self.computed += 1;
            self.key = Some(FilterKey {
                account: account.to_string(),
                thread: thread.to_string(),
                query: query.to_string(),
                starred_only,
                version,
            });
        }
        &self.indices
    }

    /// The cached result without checking its key, if any.
    pub fn cached(&self) -> Option<&[usize]> {
        self.key.as_ref().map(|_| self.indices.as_slice())
    }

    /// How many times the filter ran; tests use it to prove reuse.
    pub fn computed(&self) -> u64 {
        self.computed
    }

    /// Forget the result (account switch, logout).
    pub fn clear(&mut self) {
        self.key = None;
        self.indices = Vec::new();
    }
}

/// Messages the chat view draws, by index into the conversation's message list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibleRows<'a> {
    /// The newest messages, `start..end`, when no filter is on.
    Tail { start: usize, end: usize },
    /// A filtered list of indices, oldest first.
    Picked(&'a [usize]),
}

impl<'a> VisibleRows<'a> {
    /// The newest `limit` of `len` messages.
    pub fn tail(len: usize, limit: usize) -> Self {
        VisibleRows::Tail {
            start: len.saturating_sub(limit),
            end: len,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            VisibleRows::Tail { start, end } => end.saturating_sub(*start),
            VisibleRows::Picked(indices) => indices.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Message index of row `pos`.
    pub fn get(&self, pos: usize) -> Option<usize> {
        match self {
            VisibleRows::Tail { start, end } => {
                let index = start.checked_add(pos)?;
                (index < *end).then_some(index)
            }
            VisibleRows::Picked(indices) => indices.get(pos).copied(),
        }
    }

    /// Message indices of rows `from..to` (clamped to the rows that exist).
    pub fn span(&self, from: usize, to: usize) -> impl Iterator<Item = usize> + 'a {
        let rows = *self;
        let to = to.min(rows.len());
        (from.min(to)..to).filter_map(move |pos| rows.get(pos))
    }

    /// All message indices, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = usize> + 'a {
        self.span(0, self.len())
    }
}
