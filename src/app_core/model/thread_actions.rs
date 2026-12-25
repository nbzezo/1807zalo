//! What the menu of a conversation changes on this machine. The server is told separately.

use std::collections::HashSet;

use crate::app_core::settings::AppSettings;
use crate::chat::Thread;
use crate::unread::{clear_muted_thread, mute_key_matches, set_muted_thread};

/// Pin a conversation to the top of the list, or take it off. Returns the words for the user.
pub fn pin_thread(settings: &mut AppSettings, threads: &mut [Thread], id: &str, pin: bool) -> &'static str {
    settings.pinned_threads.retain(|pinned| pinned != id || pin);
    if pin && !settings.pinned_threads.iter().any(|pinned| pinned == id) {
        settings.pinned_threads.push(id.to_owned());
    }
    if let Some(thread) = threads.iter_mut().find(|thread| thread.id == id) {
        thread.presentation.pinned = pin;
    }
    if pin {
        "📌 Đã ghim hội thoại"
    } else {
        "Đã bỏ ghim hội thoại"
    }
}

/// Mute a conversation for `secs` from `now`, where -1 has no end, or unmute it with `None`.
/// Returns the duration the server wants.
pub fn mute_thread(
    settings: &mut AppSettings,
    threads: &mut [Thread],
    (id, is_group): (&str, bool),
    secs: Option<i64>,
    now: i64,
) -> i64 {
    match secs {
        Some(-1) => set_muted_thread(&mut settings.muted_threads, id, is_group, -1),
        Some(secs) => set_muted_thread(&mut settings.muted_threads, id, is_group, now + secs),
        None => clear_muted_thread(&mut settings.muted_threads, id, is_group),
    }
    for thread in threads.iter_mut().filter(|t| t.is_group == is_group && mute_key_matches(id, &t.id, is_group)) {
        thread.presentation.muted = secs.is_some();
        thread.unread.muted = secs.is_some();
        thread.unread.muted_until = secs.filter(|secs| *secs > 0).map(|secs| now + secs);
        thread.unread.settings_fresh = true;
        thread.unread.fresh = true;
    }
    secs.unwrap_or(-1)
}

/// Hide a conversation or show it again; either way its PIN is asked for anew. Returns the words
/// for the user.
pub fn hide_thread(
    settings: &mut AppSettings,
    threads: &mut [Thread],
    unlocked: &mut HashSet<String>,
    id: &str,
    hide: bool,
) -> &'static str {
    unlocked.remove(id);
    if hide {
        settings.hidden_threads.insert(id.to_owned());
    } else {
        settings.hidden_threads.remove(id);
    }
    if let Some(thread) = threads.iter_mut().find(|thread| thread.id == id) {
        thread.presentation.hidden = hide;
    }
    match (hide, settings.has_hidden_chat_pin()) {
        (true, true) => "🙈 Đã ẩn trò chuyện (nhập mã PIN vào ô Tìm kiếm để mở lại)",
        (true, false) => "🙈 Đã ẩn trò chuyện (gõ tên vào ô Tìm kiếm để mở lại)",
        (false, _) => "Đã bỏ ẩn trò chuyện",
    }
}

/// Place of the conversation to open once `hidden` was hidden while open.
pub fn open_after_hiding(settings: &AppSettings, threads: &[Thread], hidden: &str) -> Option<usize> {
    let shows = |t: &Thread| t.id != hidden && !settings.hidden_threads.contains(&t.id) && !t.presentation.hidden;
    threads.iter().position(shows)
}
