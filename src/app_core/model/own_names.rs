//! Names the user gave to conversations in this app. They win over the names Zalo sends, until
//! the user asks for the name from Zalo again.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::account_manager::is_safe_uin;
use crate::app_core::settings::AppSettings;
use crate::chat::{canonical_group_id, is_placeholder_thread_name, Thread};
use crate::text_norm::nfc;

/// The names of one account by conversation id.
pub type OwnNames = HashMap<String, OwnName>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnName {
    pub name: String,
    /// The newest name known from Zalo, to go back to.
    pub from_zalo: String,
    /// Whether that one is a contact name, which names from messages do not replace.
    pub from_contacts: bool,
    /// The name the user gave before and when it was dropped. Lists read before that still have it.
    #[serde(skip)]
    dropped: Option<(String, i64)>,
}

/// How long, in seconds, a list that was read before a change of the name may still arrive.
const ON_ITS_WAY: i64 = 300;

impl OwnName {
    fn is_given(&self) -> bool {
        !self.name.trim().is_empty()
    }

    fn was_just(&self, name: &str) -> bool {
        let recent = |at: i64| crate::login::unix_now() - at < ON_ITS_WAY;
        self.dropped.as_ref().is_some_and(|(dropped, at)| dropped == name && recent(*at))
    }
}

/// A new name from Zalo for the conversation `id`, which has a name of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZaloName {
    pub id: String,
    pub name: String,
    pub from_contacts: bool,
}

/// The name the user gave to a conversation of account `uin`.
pub fn of<'a>(settings: &'a AppSettings, uin: &str, id: &str) -> Option<&'a OwnName> {
    settings.own_names_by_uin.get(uin)?.get(id).filter(|own| own.is_given())
}

/// Give a conversation the name the user typed.
pub fn give(settings: &mut AppSettings, uin: &str, thread: &mut Thread, name: &str) {
    if is_safe_uin(uin) {
        let own = settings.own_names_by_uin.entry(uin.to_owned()).or_default().entry(thread.id.clone());
        let own = own.or_default();
        if own.is_given() {
            own.dropped = Some((std::mem::take(&mut own.name), crate::login::unix_now()));
        } else {
            own.from_zalo.clone_from(&thread.name);
            own.from_contacts = thread.presentation.contact_name;
        }
        own.name = name.to_owned();
    }
    put_on(thread, name);
}

/// The name from Zalo, when the user gave another one and can go back.
pub fn zalo_name<'a>(settings: &'a AppSettings, uin: &str, id: &str) -> Option<&'a str> {
    let from_zalo = of(settings, uin, id)?.from_zalo.as_str();
    (!from_zalo.trim().is_empty() && !is_placeholder_thread_name(from_zalo, id)).then_some(from_zalo)
}

/// Drop the name the user gave. Returns the words for the user.
pub fn take_back(settings: &mut AppSettings, uin: &str, thread: &mut Thread) -> Option<String> {
    let name = zalo_name(settings, uin, &thread.id)?.to_owned();
    let own = settings.own_names_by_uin.get_mut(uin)?.get_mut(&thread.id)?;
    own.dropped = Some((std::mem::take(&mut own.name), crate::login::unix_now()));
    put_on(thread, &name);
    thread.presentation.contact_name = own.from_contacts;
    Some(format!("Đã dùng lại tên từ Zalo: {name}"))
}

/// Show the names the user gave on `threads`, which came from the store or from Zalo.
pub fn show(settings: &AppSettings, uin: &str, threads: &mut [Thread]) {
    let Some(names) = settings.own_names_by_uin.get(uin).filter(|names| !names.is_empty()) else { return };
    for thread in threads {
        if let Some(own) = names.get(&thread.id).filter(|own| own.is_given()) {
            put_on(thread, &own.name);
        }
    }
}

/// Show the name the user gave on news from Zalo. Returns the name Zalo has now, when it is new.
pub fn show_on_news(settings: &AppSettings, uin: &str, update: &mut Thread) -> Option<ZaloName> {
    let own = settings.own_names_by_uin.get(uin)?.get(&update.id)?;
    let told = nfc(update.name.trim()).into_owned();
    let is_old = own.was_just(&told);
    if !own.is_given() {
        if is_old {
            put_on(update, &own.from_zalo);
            update.presentation.contact_name = own.from_contacts;
        }
        return None;
    }
    let from_contacts = update.presentation.contact_name;
    let is_new = (from_contacts || !own.from_contacts)
        && !is_old
        && !told.is_empty()
        && !is_placeholder_thread_name(&told, &update.id)
        && told != own.name
        && told != own.from_zalo;
    put_on(update, &own.name);
    is_new.then(|| ZaloName { id: update.id.clone(), name: told, from_contacts })
}

/// What is new for [`learn`] in the names the server has for groups, by bare group id.
pub fn new_group_names(
    settings: &AppSettings,
    uin: &str,
    threads: &[Thread],
    names: &[(String, String)],
) -> Vec<ZaloName> {
    let renamed = threads.iter().filter(|thread| thread.is_group).filter_map(|thread| {
        let own = of(settings, uin, &thread.id)?;
        let bare = canonical_group_id(&thread.id);
        let (_, name) = names.iter().find(|(id, name)| *id == bare && *name != own.from_zalo)?;
        Some(ZaloName { id: thread.id.clone(), name: name.clone(), from_contacts: false })
    });
    renamed.collect()
}

/// Keep the names Zalo has now, by conversation id. Returns whether any was new.
pub fn learn(settings: &mut AppSettings, uin: &str, names: Vec<ZaloName>) -> bool {
    let Some(own) = settings.own_names_by_uin.get_mut(uin).filter(|_| !names.is_empty()) else { return false };
    let mut changed = false;
    for ZaloName { id, name, from_contacts } in names {
        if let Some(own) = own.get_mut(&id).filter(|own| own.from_zalo != name) {
            (own.from_zalo, own.from_contacts) = (name, from_contacts);
            changed = true;
        }
    }
    changed
}

/// The person of `from` is listed as `to` now: what the user last chose for them holds there.
pub(super) fn follow(settings: &mut AppSettings, uin: &str, from: &str, to: &str) {
    let Some(names) = settings.own_names_by_uin.get_mut(uin) else { return };
    if let Some(own) = names.get(from).cloned() {
        names.insert(to.to_owned(), own);
    }
}

fn put_on(thread: &mut Thread, name: &str) {
    name.clone_into(&mut thread.name);
    thread.presentation.contact_name = true;
}
