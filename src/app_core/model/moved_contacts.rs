//! Zalo sometimes lists the same person under a new id. What the user made or set for them goes
//! along: names, pins, muting, hiding, folders, labels, drafts, waiting files, planned and saved
//! messages, scripts.

use std::collections::{HashMap, HashSet};

use super::composer::{Composer, Drafts};
use super::own_names;
use super::planned::Planned;
use super::saved::SavedBox;
use super::thread_info::ThreadInfo;
use super::thread_scripts::ThreadScripts;
use super::threads::ThreadDataState;
use crate::app_core::settings::AppSettings;
use crate::thread_draft::DraftChangeLog;
use crate::unread::{active_mute_until, clear_muted_thread, set_muted_thread};

/// A person who is listed under another id now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
    /// Their conversation was open under the old id.
    pub was_open: bool,
}

/// What a frontend holds by conversation id, apart from the conversations.
pub struct Held<'a, T> {
    pub data: &'a ThreadDataState,
    pub settings: &'a mut AppSettings,
    pub unlocked: &'a mut HashSet<String>,
    pub composer: &'a mut Composer<T>,
    pub drafts: &'a mut Drafts,
    pub changes: &'a mut DraftChangeLog,
    pub labels: Option<&'a mut HashMap<String, Vec<i64>>>,
    pub planned: &'a mut Planned,
    pub saved: &'a mut SavedBox,
    pub scripts: &'a mut ThreadScripts,
    pub info: &'a mut ThreadInfo,
}

/// Let everything in `held` go along with the person. `uin` is the account on screen.
pub fn follow<T>(moved: &Moved, uin: &str, mut held: Held<T>) {
    let Moved { from, to, .. } = moved;
    follow_settings(held.settings, uin, from, to);
    if held.unlocked.contains(from) {
        held.unlocked.insert(to.clone());
    }
    held.composer.follow(held.data, held.drafts, moved);
    held.changes.note_change(from);
    held.changes.note_change(to);
    if let Some(labels) = held.labels.as_mut() {
        let old = labels.remove(from).unwrap_or_default();
        if !old.is_empty() {
            let kept = labels.entry(to.clone()).or_default();
            let new: Vec<i64> = old.into_iter().filter(|label| !kept.contains(label)).collect();
            kept.extend(new);
        }
    }
    held.planned.follow(from, to);
    held.saved
        .items
        .iter_mut()
        .filter(|item| item.thread_id == *from)
        .for_each(|item| to.clone_into(&mut item.thread_id));
    held.scripts.follow(from, to);
    held.info.follow(from, to);
}

/// Queue the same for the database of `uin`.
pub fn store(uin: &str, moved: &[Moved]) {
    let db = crate::store::db_path_for_account(uin);
    for one in moved {
        let (uin, from, to) = (uin.to_owned(), one.from.clone(), one.to.clone());
        crate::store_jobs::shared().submit(db.clone(), "contacts::follow", move |store| {
            crate::contact_move::move_rows(&mut store.conn, &uin, &from, &to)
        });
    }
}

/// The old id stays hidden and named as well: messages stored under it may still be listed.
fn follow_settings(settings: &mut AppSettings, uin: &str, from: &str, to: &str) {
    rename(&mut settings.pinned_threads, from, to);
    settings.chat_folders.iter_mut().for_each(|folder| rename(&mut folder.thread_ids, from, to));
    if settings.hidden_threads.contains(from) {
        settings.hidden_threads.insert(to.to_owned());
    }
    let now = crate::login::unix_now();
    let muted = &mut settings.muted_threads;
    if let Some(until) = active_mute_until(muted, from, false, now) {
        clear_muted_thread(muted, from, false);
        if active_mute_until(muted, to, false, now).is_none() {
            set_muted_thread(muted, to, false, until);
        }
    }
    if let Some(label) = settings.thread_labels.remove(from) {
        settings.thread_labels.entry(to.to_owned()).or_insert(label);
    }
    own_names::follow(settings, uin, from, to);
}

/// Put `to` where `from` was, unless it is in the list.
fn rename(ids: &mut Vec<String>, from: &str, to: &str) {
    let listed = ids.iter().any(|id| id == to);
    ids.retain(|id| id != from || !listed);
    ids.iter_mut().filter(|id| *id == from).for_each(|id| to.clone_into(id));
}
