//! Rows of an open conversation: which messages share a row, where a date stands between them and
//! which bubbles belong together.

use super::message_kind::{is_zalo_file_or_video_message, is_zalo_photo_message};
use crate::chat::{sidebar_sender_id, ChatMessage, OaRichCard, Thread};
use crate::clock::normalize_ts_ms;
use crate::in_chat_filter::VisibleRows;
use crate::member_lookup::MemberLookup;
use crate::row_layout::{newer_than, signature_of, stable_row_key, RowShape, RowSpec};

/// Return `true` when a date/time separator pill should be inserted before `curr`.
pub fn should_show_time_divider(prev: Option<&ChatMessage>, curr: &ChatMessage) -> bool {
    let Some(prev) = prev else {
        return true;
    };
    let prev_ms = normalize_ts_ms(prev.ts);
    let curr_ms = normalize_ts_ms(curr.ts);
    if prev_ms > 0 && curr_ms > 0 {
        let tz_offset_sec = 7 * 3600; // UTC+7 (Vietnam)
        let prev_day = (prev_ms / 1000 + tz_offset_sec) / 86_400;
        let curr_day = (curr_ms / 1000 + tz_offset_sec) / 86_400;
        if prev_day != curr_day {
            return true;
        }
        return (curr_ms - prev_ms).abs() >= 30 * 60 * 1000;
    }
    false
}

/// Format the label for a centered date/time separator pill.
pub fn format_time_divider_label(msg: &ChatMessage) -> String {
    let ts_ms = normalize_ts_ms(msg.ts);
    if ts_ms <= 0 {
        return if msg.time.is_empty() {
            "Cuộc trò chuyện".to_string()
        } else {
            format!("Hôm nay • {}", msg.time)
        };
    }
    let tz_offset_sec = 7 * 3600;
    let local_sec = ts_ms / 1000 + tz_offset_sec;
    let msg_day = local_sec.div_euclid(86_400);
    let sec_of_day = local_sec.rem_euclid(86_400);
    let hh = sec_of_day / 3600;
    let mm = (sec_of_day % 3600) / 60;

    let now_sec = crate::login::unix_now() + tz_offset_sec;
    let today_day = now_sec.div_euclid(86_400);
    let (y, m, d) = civil_from_days(msg_day);

    if msg_day == today_day {
        format!("Hôm nay • {hh:02}:{mm:02}")
    } else if msg_day == today_day - 1 {
        format!("Hôm qua • {hh:02}:{mm:02}")
    } else {
        format!("{d:02}/{m:02}/{y}")
    }
}

/// Convert days since 1970-01-01 into `(year, month, day)` (Howard Hinnant's algorithm).
pub(crate) fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m, d)
}

/// Detect whether `msg` is a system/event notification rather than a user speech bubble.
pub fn is_system_notice_message(msg: &ChatMessage) -> bool {
    if msg.id.starts_with("sys_") || msg.kind == crate::message_model::MessageKind::System {
        return true;
    }
    let t = msg.text.trim();
    t.starts_with("[Hệ thống]")
        || t.starts_with("[Thông báo]")
        || (t.starts_with("Bạn và ") && t.contains("đã trở thành bạn bè"))
        || t.contains("đã thêm bạn vào nhóm")
        || t.contains("đã tham gia nhóm")
        || t.contains("đã rời khỏi nhóm")
        || t.contains("đã đổi tên nhóm")
        || t.contains("đã ghim tin nhắn")
        || t.contains("đã bỏ ghim tin nhắn")
}

/// `a` and `b`, one after the other, belong to one group of bubbles.
pub fn same_message_cluster(a: &ChatMessage, b: &ChatMessage, is_group: bool) -> bool {
    if is_system_notice_message(a) || is_system_notice_message(b) {
        return false;
    }
    if a.is_outgoing != b.is_outgoing {
        return false;
    }
    if is_group && a.sender != b.sender {
        return false;
    }
    if should_show_time_divider(Some(a), b) {
        return false;
    }
    let a_ms = normalize_ts_ms(a.ts);
    let b_ms = normalize_ts_ms(b.ts);
    !(a_ms > 0 && b_ms > 0 && (b_ms - a_ms).abs() > 10 * 60 * 1000)
}

/// For each message in display order: the album run length when it starts a run of two or
/// more consecutive photos from the same side and sender sharing a `media_group` id (or sent
/// consecutively within a short burst when `media_group` is absent), `0` when it belongs to a
/// run started earlier (not drawn on its own), and `1` otherwise.
pub fn album_run_lengths(msgs: &[&ChatMessage]) -> Vec<usize> {
    let is_eligible_photo = |m: &ChatMessage| -> bool {
        let text = m.text.trim();
        let recalled = text == "[Tin nhắn đã thu hồi]" || text.starts_with("[Đã thu hồi]");
        !recalled && is_zalo_photo_message(m)
    };
    let album_key = |m: &ChatMessage| -> Option<(String, bool, String)> {
        let group = m.media_group.as_ref()?;
        let sender_key = if m.is_outgoing { String::new() } else { m.sender.clone() };
        is_eligible_photo(m).then(|| (group.id.clone(), m.is_outgoing, sender_key))
    };
    let mut out = vec![1usize; msgs.len()];
    let mut i = 0;
    while i < msgs.len() {
        if let Some(key) = album_key(msgs[i]) {
            let mut end = i + 1;
            while end < msgs.len() && album_key(msgs[end]).as_ref() == Some(&key) {
                end += 1;
            }
            if end - i >= 2 {
                out[i] = end - i;
                for slot in &mut out[i + 1..end] {
                    *slot = 0;
                }
            }
            i = end;
            continue;
        }
        if is_eligible_photo(msgs[i]) && msgs[i].media_group.is_none() && msgs[i].ts > 0 {
            let mut end = i + 1;
            while end < msgs.len()
                && end - i < 9
                && is_eligible_photo(msgs[end])
                && msgs[end].media_group.is_none()
                && msgs[end].ts > 0
                && msgs[end].is_outgoing == msgs[i].is_outgoing
                && (msgs[end].is_outgoing || msgs[end].sender == msgs[i].sender)
                && (msgs[end].ts - msgs[end - 1].ts).abs() <= 15_000
            {
                end += 1;
            }
            if end - i >= 2 {
                out[i] = end - i;
                for slot in &mut out[i + 1..end] {
                    *slot = 0;
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

/// Most new messages counted on the "scroll down" button; more show as "99+".
pub const NEW_BELOW_CAP: usize = 99;

/// Received messages newer than the one with key `seen`, at most [`NEW_BELOW_CAP`]. The key of the newest
/// message is what a reader at the end of the list has seen.
pub fn new_below(messages: &[ChatMessage], seen: &str) -> usize {
    newer_than(messages.iter().rev().map(|msg| (message_key(msg), msg.is_outgoing)), seen, NEW_BELOW_CAP)
}

/// Text of the count on that button.
pub fn new_below_label(count: usize) -> String {
    if count >= NEW_BELOW_CAP {
        format!("{NEW_BELOW_CAP}+")
    } else {
        count.to_string()
    }
}

/// What names a message even after the server gave it an id.
pub fn message_key(message: &ChatMessage) -> &str {
    stable_row_key(&message.client_message_id, &message.id)
}

/// Row specs of the culled chat list: one per bubble, album or system notice of `visible`,
/// grouped exactly as the list draws them.
pub fn chat_row_specs(messages: &[ChatMessage], visible: VisibleRows<'_>, is_group: bool) -> Vec<RowSpec> {
    let msgs: Vec<&ChatMessage> = visible.iter().map(|i| &messages[i]).collect();
    let runs = album_run_lengths(&msgs);
    let last_outgoing = messages.iter().rposition(|m| m.is_outgoing && !is_system_notice_message(m));
    let mut specs = Vec::with_capacity(msgs.len());
    for (pos, &run) in runs.iter().enumerate() {
        if run == 0 {
            continue;
        }
        let msg = msgs[pos];
        let prev = pos.checked_sub(1).and_then(|p| msgs.get(p).copied());
        let next = msgs.get(pos + run).copied();
        let members: Vec<usize> = visible.span(pos, pos + run).collect();
        let divider = should_show_time_divider(prev, msg);
        let system = is_system_notice_message(msg);
        let shape = if system {
            RowShape::System { poll_card: is_group && crate::poll::poll_ref(msg).is_some() }
        } else if run >= 2 {
            RowShape::Album { count: run }
        } else if msg.sticker_id.is_some() {
            RowShape::Sticker
        } else if is_zalo_photo_message(msg) || (is_zalo_file_or_video_message(msg) && msg.media_size.is_some()) {
            RowShape::Image { size: msg.media_size }
        } else if is_zalo_file_or_video_message(msg) {
            RowShape::File
        } else if msg.link_title.is_some() || msg.link_thumb.is_some() || msg.oa_card.is_some() {
            RowShape::Card
        } else {
            RowShape::Text { chars: msg.text.chars().count(), lines: msg.text.lines().count() }
        };
        let prev_same = prev.is_some_and(|p| same_message_cluster(p, msg, is_group));
        let next_same = next.is_some_and(|n| same_message_cluster(msg, n, is_group));
        let latest = last_outgoing.is_some_and(|l| members.contains(&l));
        let has_reactions = !msg.reactions.is_empty() || !msg.reaction_summaries.is_empty();
        let extra_lines =
            2 * u8::from(msg.reply_to_id.is_some()) + u8::from(has_reactions) + 2 * u8::from(msg.translation.is_some());
        let signature = signature_of(&(
            (members.len(), msg.text.len(), msg.translation.as_ref().map(String::len)),
            (msg.reactions.len(), msg.reaction_summaries.len(), msg.edited),
            (msg.is_starred, msg.is_pinned, msg.media_size, msg.link_title.is_some()),
            [&msg.link_url, &msg.link_desc, &msg.link_thumb, &msg.reply_to_text]
                .map(|text| text.as_ref().map(String::len)),
            (divider, prev_same, next_same, latest, msg.oa_card.as_ref().map(OaRichCard::richness)),
            (std::mem::discriminant(&msg.delivery), msg.id.len(), msg.sender.len()),
        ));
        specs.push(RowSpec {
            key: message_key(msg).to_owned(),
            pos,
            messages: members,
            shape,
            divider,
            extra_lines,
            signature,
        });
    }
    specs
}

/// Bubbles rendered per step in the chat view; "Tải thêm tin nhắn cũ" adds another step.
pub const CHAT_RENDER_STEP: usize = 150;

/// Whether the sender field of a message holds a name rather than an id.
pub fn sender_is_name(msg: &ChatMessage) -> bool {
    !msg.sender.is_empty() && msg.sender != "0" && !msg.sender.chars().all(|c| c.is_ascii_digit())
}

/// Name for the sender of `msg` when [`sender_is_name`] fails, and the sender's picture.
pub fn sender_fallback<'a>(
    msg: &ChatMessage,
    thread: &'a Thread,
    members: &'a MemberLookup,
) -> (&'a str, Option<&'a str>) {
    if !thread.is_group {
        return (&thread.name, thread.avatar.as_deref());
    }
    let id =
        sidebar_sender_id(msg).or_else(|| msg.sender.chars().all(|c| c.is_ascii_digit()).then(|| msg.sender.clone()));
    let id = id.as_deref();
    let name = id.and_then(|id| members.name(id)).unwrap_or(&thread.name);
    (name, id.and_then(|id| members.avatar(id)).or_else(|| members.avatar(&msg.sender)))
}
