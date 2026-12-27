//! Deleting a conversation: confirmation wording, list reselection and the order of steps.
//!
//! The local delete runs first (through the thread-persistence queue, so earlier batches land
//! before it); only when it succeeds is the server asked to delete the conversation for this
//! side. A failed local delete puts the conversation back and never calls the server.

use crate::chat::{SidebarPresentation, Thread};
use crate::message_edit::RecallResult;

/// Confirmation text: what deleting a conversation actually does.
pub const CONFIRM_TEXT: &str = "Cuộc trò chuyện sẽ bị xoá khỏi máy này và khỏi danh sách trò chuyện trên tài khoản Zalo của bạn (chỉ phía bạn; người kia vẫn giữ tin nhắn). Không thể hoàn tác.";

/// Shown when the local delete succeeded but the server delete did not.
pub const SERVER_FAIL_TEXT: &str = "Đã xoá trên máy này, nhưng chưa xoá được trên tài khoản Zalo. Cuộc trò chuyện có thể xuất hiện lại sau khi đồng bộ.";

/// Shown when the local delete failed; the conversation is put back.
pub fn local_fail_text(error: &str) -> String {
    format!("Không xoá được dữ liệu cuộc trò chuyện trên máy: {error}")
}

/// Shown when clearing a conversation's history on this device failed; the messages come back.
pub fn clear_fail_text(error: &str) -> String {
    format!("Không xoá được lịch sử trò chuyện trên máy: {error}")
}

/// Shown when deleting a left group's data on this device failed.
pub fn leave_local_fail_text(error: &str) -> String {
    format!("Không xoá được dữ liệu nhóm trên máy: {error}")
}

/// Put the messages of a failed history clear back: `saved` first, then the messages that
/// arrived since (`now`) that are not among them. Returns whether any such message arrived.
pub fn restore_cleared_messages(now: &mut Vec<crate::chat::ChatMessage>, saved: Vec<crate::chat::ChatMessage>) -> bool {
    let arrived: Vec<_> = std::mem::take(now)
        .into_iter()
        .filter(|m| !saved.iter().any(|s| s.id == m.id))
        .collect();
    let any = !arrived.is_empty();
    *now = saved;
    now.extend(arrived);
    any
}

/// Shown once the local delete succeeded.
pub fn deleted_toast(name: &str) -> String {
    format!("Đã xoá hội thoại \"{name}\"")
}

/// What stays of a deleted conversation with a friend, who is still in the contacts: the person,
/// without a message. The same entry comes with the friends of the account.
pub fn left_contact(thread: &Thread) -> Option<Thread> {
    let known = &thread.presentation;
    let is_friend = known.is_friend.unwrap_or(known.contact_name);
    let is_person = !thread.is_group && !crate::chat::is_oa_or_system_thread(thread);
    (is_friend && is_person).then(|| Thread {
        id: thread.id.clone(),
        name: thread.name.clone(),
        avatar: thread.avatar.clone(),
        presentation: SidebarPresentation {
            is_friend: known.is_friend,
            contact_name: known.contact_name,
            hidden: known.hidden,
            muted: known.muted,
            ..Default::default()
        },
        ..Default::default()
    })
}

/// The conversations of `list` to store: of the `closed` ones only friends stay, as contacts.
pub fn storable(list: &[Thread], closed: &std::collections::HashSet<String>) -> Vec<Thread> {
    let stored = |thread: &Thread| if closed.contains(&thread.id) { left_contact(thread) } else { Some(thread.clone()) };
    list.iter().filter_map(stored).collect()
}

/// Confirmation text with the scheduled messages that will be cancelled: `Some(n)` the count read
/// when the dialog opened, `None` when it could not be read.
pub fn confirm_text(scheduled: Option<usize>) -> String {
    match scheduled {
        Some(0) => CONFIRM_TEXT.to_string(),
        Some(n) => format!("{CONFIRM_TEXT}\n{n} tin hẹn giờ gửi tới cuộc trò chuyện này sẽ bị huỷ."),
        None => format!("{CONFIRM_TEXT}\nTin hẹn giờ gửi tới cuộc trò chuyện này (nếu có) sẽ bị huỷ."),
    }
}

/// Success toast with the number of scheduled messages actually cancelled.
pub fn success_toast(name: &str, cancelled: usize) -> String {
    if cancelled == 0 {
        deleted_toast(name)
    } else {
        format!("{}. Đã huỷ {cancelled} tin hẹn giờ.", deleted_toast(name))
    }
}

/// Where the deleted row was and which row is selected afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Removal {
    /// Index of the deleted thread in the list before removal.
    pub pos: usize,
    /// Selected index after removal (0 when the list becomes empty).
    pub selected: usize,
    /// The deleted thread was the open one.
    pub was_open: bool,
}

/// Plan removing `deleted` from a list whose ids are `ids` (before removal) while `selected`
/// is open. `visible` is the sidebar's current order (filtered and sorted). The open
/// conversation stays open (its index shifts when a row above it goes); deleting the open one
/// opens its visible neighbour (the row below in the sidebar, else the row above), falling back
/// to the row that takes its place in `ids`. `None` when `deleted` is not in the list: nothing
/// is removed.
pub fn plan_removal<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    visible: &[&str],
    selected: usize,
    deleted: &str,
) -> Option<Removal> {
    let ids: Vec<&str> = ids.into_iter().collect();
    let pos = ids.iter().position(|id| *id == deleted)?;
    let last_after = ids.len().saturating_sub(2);
    let index_after = |id: &str| {
        ids.iter()
            .position(|x| *x == id)
            .filter(|i| *i != pos)
            .map(|i| if i > pos { i - 1 } else { i })
    };
    let visible_neighbour = visible.iter().position(|id| *id == deleted).and_then(|k| {
        visible
            .get(k + 1)
            .or_else(|| k.checked_sub(1).and_then(|p| visible.get(p)))
            .and_then(|id| index_after(id))
    });
    let (selected, was_open) = if pos == selected {
        (visible_neighbour.unwrap_or_else(|| pos.min(last_after)), true)
    } else if pos < selected {
        (selected - 1, false)
    } else {
        (selected.min(last_after), false)
    };
    Some(Removal { pos, selected, was_open })
}

/// Index to put `thread_id` back at after a failed local delete. `order_before` is the list
/// order when it was removed: it goes before the nearest following row that is in the list now,
/// else after the nearest preceding one, else at its old index (clamped). Restoring several
/// overlapping deletes in any order rebuilds the original order.
pub fn restore_position(
    ids_now: &[&str],
    order_before: &[&str],
    thread_id: &str,
    original_pos: usize,
) -> usize {
    let at = order_before.iter().position(|id| *id == thread_id);
    let following = at.and_then(|k| {
        order_before[k + 1..]
            .iter()
            .find_map(|next| ids_now.iter().position(|id| id == next))
    });
    let preceding = || {
        at.and_then(|k| {
            order_before[..k]
                .iter()
                .rev()
                .find_map(|prev| ids_now.iter().position(|id| id == prev))
                .map(|i| i + 1)
        })
    };
    following
        .or_else(preceding)
        .unwrap_or_else(|| original_pos.min(ids_now.len()))
}

/// The list order including conversations whose delete is still pending, each put back where
/// it was (`pending`: id, order when it was removed, old index; in the order they were removed).
/// A new delete records this order, so overlapping deletes restore in their original places.
pub fn order_with_pending(ids_now: &[&str], pending: &[(&str, &[&str], usize)]) -> Vec<String> {
    let mut order: Vec<String> = ids_now.iter().map(|id| (*id).to_string()).collect();
    for (id, before, pos) in pending {
        let refs: Vec<&str> = order.iter().map(String::as_str).collect();
        let at = restore_position(&refs, before, id, *pos);
        order.insert(at, (*id).to_string());
    }
    order
}

/// Fold an incoming copy of a conversation whose delete is pending into the held copy (with the
/// list's own merge rules), so a failed delete brings back messages that arrived meanwhile.
pub fn fold_incoming(held: &mut crate::chat::Thread, incoming: crate::chat::Thread) {
    crate::chat::merge_thread_into(held, incoming, false);
}

/// Where a send result (confirmation or failure) lands: the shown list first, else the copy
/// held back by a running delete, so a failed delete brings the conversation back with the
/// message's real state. `true` marks a held copy: it must not be written to the store while
/// its delete runs (the restore writes it back if the delete fails).
pub fn send_owner<'a>(
    shown: &'a mut [crate::chat::Thread],
    held: impl IntoIterator<Item = &'a mut crate::chat::Thread>,
    thread_id: &str,
    client_id: &str,
) -> Option<(&'a mut crate::chat::Thread, bool)> {
    if let Some(index) = crate::outgoing::owner_index(shown, thread_id, client_id) {
        return shown.get_mut(index).map(|t| (t, false));
    }
    let mut held: Vec<&'a mut crate::chat::Thread> = held.into_iter().collect();
    let index = crate::outgoing::owner_index(&held, thread_id, client_id)?;
    Some((held.swap_remove(index), true))
}

/// What follows the local delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterLocal {
    /// Local data is gone (with this many scheduled messages cancelled): ask the server to
    /// delete the conversation for this side.
    DeleteOnServer(usize),
    /// Local delete failed: put the conversation back, report, and do not call the server.
    RestoreAndReport(String),
}

/// Next step after the local delete finished with `result`.
pub fn after_local(result: &Result<usize, String>) -> AfterLocal {
    match result {
        Ok(cancelled) => AfterLocal::DeleteOnServer(*cancelled),
        Err(e) => AfterLocal::RestoreAndReport(local_fail_text(e)),
    }
}

/// Outcome of the server delete: only an explicit `error_code` 0 counts as deleted; a server
/// error code, a transport error and an unrecognised reply are failures with a reason for the log.
pub fn server_outcome(response: &Result<serde_json::Value, String>) -> Result<(), String> {
    match response {
        Ok(resp) => match crate::message_edit::classify_recall(resp) {
            RecallResult::Ok => Ok(()),
            RecallResult::ServerError(code) => Err(format!("server error {code}")),
            RecallResult::Transport | RecallResult::Unrecognized => {
                Err("unrecognised delete response".to_string())
            }
        },
        Err(_) => Err("transport error".to_string()),
    }
}
