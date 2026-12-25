//! Composer draft bookkeeping for thread switches, kept free of GUI state so it can be tested.
//!
//! The GUI owns three collections (draft text per thread, reply reference per thread and the set
//! of threads that have a draft). [`plan_switch`] updates them exactly like the GUI did before
//! and tells the caller what to show in the composer and what to persist to SQLite.

use std::collections::{HashMap, HashSet};

/// Mutable view over the GUI's draft collections.
pub struct DraftMaps<'a> {
    pub text: &'a mut HashMap<String, String>,
    pub reply: &'a mut HashMap<String, String>,
    pub threads: &'a mut HashSet<String>,
}

/// A draft row to write with `MessageStore::set_draft` (blank text and reply deletes the row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistDraft {
    pub thread_id: String,
    pub text: String,
    pub reply_ref: String,
}

/// Outcome of a thread switch request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchPlan {
    /// The target is the thread already open; only its current index is reported.
    Same { index: usize },
    /// The old draft has been stored; the composer must show `composer` and `reply_ref`.
    Switch {
        index: usize,
        composer: String,
        reply_ref: Option<String>,
        persist: Option<PersistDraft>,
    },
}

/// Store the composer state of `thread_id` in the maps and return the row to persist.
///
/// Blank text and blank reply reference forget the draft entirely.
pub fn save(maps: &mut DraftMaps<'_>, thread_id: &str, text: &str, reply_ref: &str) -> PersistDraft {
    let has_text = !text.trim().is_empty();
    let has_reply = !reply_ref.trim().is_empty();
    if has_text {
        maps.text.insert(thread_id.to_string(), text.to_string());
    } else {
        maps.text.remove(thread_id);
    }
    if has_reply {
        maps.reply.insert(thread_id.to_string(), reply_ref.to_string());
    } else {
        maps.reply.remove(thread_id);
    }
    if has_text || has_reply {
        maps.threads.insert(thread_id.to_string());
    } else {
        maps.threads.remove(thread_id);
    }
    PersistDraft {
        thread_id: thread_id.to_string(),
        text: text.to_string(),
        reply_ref: reply_ref.to_string(),
    }
}

/// `current` with `added` after it on a new line, unless `current` is blank (then `added`) or
/// already holds `added`. Used where a recovered unsent text meets text typed meanwhile, so
/// neither is lost.
pub fn merge_text(current: &str, added: &str) -> String {
    if current.trim().is_empty() {
        added.to_string()
    } else if added.trim().is_empty() || current.contains(added) {
        current.to_string()
    } else {
        format!("{current}\n{added}")
    }
}

/// Draft text and reply reference stored for `thread_id`.
pub fn load(text: &HashMap<String, String>, reply: &HashMap<String, String>, thread_id: &str) -> (String, Option<String>) {
    (text.get(thread_id).cloned().unwrap_or_default(), reply.get(thread_id).cloned())
}

/// Plan a switch from `old_tid` to `new_tid`, addressing both threads by id.
///
/// `ids` is the thread list at the moment of the switch; `None` means `new_tid` is no longer in it
/// and nothing was changed. While a message is being edited, `editing_draft` holds the draft the
/// composer had before editing started: that draft is what gets saved for the old thread, not the
/// edit text. An empty `old_tid` (nothing selected) skips saving.
pub fn plan_switch<'i>(
    mut maps: DraftMaps<'_>,
    ids: impl IntoIterator<Item = &'i str>,
    old_tid: &str,
    new_tid: &str,
    composer: &str,
    editing_draft: Option<String>,
    reply_ref: &str,
) -> Option<SwitchPlan> {
    let index = ids.into_iter().position(|id| id == new_tid)?;
    if old_tid == new_tid {
        return Some(SwitchPlan::Same { index });
    }
    let leaving_text = editing_draft.unwrap_or_else(|| composer.to_string());
    let persist = (!old_tid.is_empty()).then(|| save(&mut maps, old_tid, &leaving_text, reply_ref));
    let (composer, reply_ref) = load(maps.text, maps.reply, new_tid);
    Some(SwitchPlan::Switch { index, composer, reply_ref, persist })
}

/// Drafts read from SQLite for the GUI: threads with a draft (badges) and the stored rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedDrafts {
    pub draft_threads: Vec<String>,
    pub drafts: Vec<crate::store::DraftEntry>,
}

impl LoadedDrafts {
    pub fn read(store: &crate::store::MessageStore) -> Self {
        let draft_threads = store.list_draft_threads();
        let drafts = draft_threads.iter().filter_map(|tid| store.get_draft(tid)).collect();
        Self { draft_threads, drafts }
    }
}

/// Draft changes the GUI made (save, clear, removal), numbered, so a draft read queued before a
/// change can tell which of its rows the change has made stale.
#[derive(Debug, Default)]
pub struct DraftChangeLog {
    seq: u64,
    changed: HashMap<String, u64>,
}

impl DraftChangeLog {
    /// Record that the draft of `thread_id` changed in memory now.
    pub fn note_change(&mut self, thread_id: &str) {
        self.seq += 1;
        self.changed.insert(thread_id.to_string(), self.seq);
    }

    /// The position to hand to a read being queued now.
    pub fn mark(&self) -> u64 {
        self.seq
    }

    /// Whether the draft of `thread_id` changed after `mark` was taken.
    pub fn changed_since(&self, thread_id: &str, mark: u64) -> bool {
        self.changed.get(thread_id).is_some_and(|&at| at > mark)
    }
}

/// Apply drafts read from SQLite. Badges follow the store and a stored draft fills a thread
/// that has none in memory, except for threads whose draft changed after `mark`: the read was
/// queued before that change, so for them what memory holds now is kept as it is.
pub fn apply_loaded_drafts(maps: &mut DraftMaps<'_>, loaded: LoadedDrafts, log: &DraftChangeLog, mark: u64) {
    let kept: Vec<String> = maps
        .threads
        .iter()
        .filter(|tid| log.changed_since(tid, mark))
        .cloned()
        .collect();
    *maps.threads = loaded
        .draft_threads
        .into_iter()
        .filter(|tid| !log.changed_since(tid, mark))
        .chain(kept)
        .collect();
    for d in loaded.drafts {
        if log.changed_since(&d.thread_id, mark) || maps.text.contains_key(&d.thread_id) {
            continue;
        }
        if !d.text.is_empty() {
            maps.text.insert(d.thread_id.clone(), d.text);
        }
        if !d.reply_ref.is_empty() {
            maps.reply.insert(d.thread_id, d.reply_ref);
        }
    }
}
