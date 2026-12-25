//! Text on the rows of the conversation list.

use crate::chat::Thread;

fn trim_hhmmss_fallback(fallback: &str) -> &str {
    let b = fallback.as_bytes();
    if b.len() == 8
        && b[2] == b':'
        && b[5] == b':'
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[3].is_ascii_digit()
        && b[4].is_ascii_digit()
        && b[6].is_ascii_digit()
        && b[7].is_ascii_digit()
    {
        &fallback[..5]
    } else {
        fallback
    }
}

/// Time shown at the right of a row: hour today, else day and month, with the year when it differs.
pub fn row_time(ts_raw: i64, now_unix_secs: i64, fallback: &str) -> String {
    use chrono::{Datelike, Timelike};
    let clean_fb = trim_hhmmss_fallback(fallback);
    if ts_raw <= 0 {
        return clean_fb.to_string();
    }
    let secs = if ts_raw > 10_000_000_000 { ts_raw / 1000 } else { ts_raw };
    let (Some(utc_dt), Some(now_utc)) =
        (chrono::DateTime::from_timestamp(secs, 0), chrono::DateTime::from_timestamp(now_unix_secs, 0))
    else {
        return clean_fb.to_string();
    };
    let dt = utc_dt.with_timezone(&chrono::Local);
    let now_dt = now_utc.with_timezone(&chrono::Local);
    if dt.date_naive() == now_dt.date_naive() {
        format!("{:02}:{:02}", dt.hour(), dt.minute())
    } else if dt.year() == now_dt.year() {
        format!("{:02}/{:02}", dt.day(), dt.month())
    } else {
        format!("{:02}/{:02}/{:02}", dt.day(), dt.month(), dt.year().rem_euclid(100))
    }
}

/// A stored preview without Zalo's shortcodes and raw bracket markers, and whether it is a video
/// (`true`) or voice (`false`) call. A bare "/" stays as typed.
pub fn sanitize_preview(raw: &str) -> (Option<bool>, String) {
    let normalized = crate::text_norm::nfc(raw);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return (None, String::new());
    }
    let call_icon = if trimmed.starts_with("📹")
        || trimmed.starts_with("Cuộc gọi video")
        || trimmed.contains("Cuộc gọi video")
    {
        Some(true)
    } else if trimmed.starts_with("📞") || trimmed.starts_with("Cuộc gọi thoại") || trimmed.contains("Cuộc gọi thoại")
    {
        Some(false)
    } else {
        None
    };
    let stripped = trimmed.trim_start_matches('📞').trim_start_matches('📹').trim();
    let mut out = String::with_capacity(stripped.len());
    let mut rest = stripped;
    while let Some(start) = rest.find("[^") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("^]") {
            let token = &after[..end];
            if !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit() || b == b',') {
                out.push_str("Nhãn dán");
                rest = &after[end + 2..];
                continue;
            }
        }
        out.push_str("[^");
        rest = after;
    }
    out.push_str(rest);
    let converted = crate::chat::text_emoticons_to_emoji(&out);
    let preview = converted.trim();
    let cleaned = if preview.contains("#ami_") {
        "Nhãn dán".to_string()
    } else if let Some(rest) = preview.strip_prefix("[Hình ảnh] ") {
        format!("Ảnh: {}", rest.trim())
    } else if let Some(rest) = preview.strip_prefix("[Tập tin] ") {
        format!("Tệp: {}", rest.trim())
    } else if let Some(rest) = preview.strip_prefix("[Link] ").or_else(|| preview.strip_prefix("[Liên kết] ")) {
        format!("Liên kết: {}", rest.trim())
    } else if preview.starts_with("[Nhãn dán] ") || preview == "[Nhãn dán]" {
        "Nhãn dán".to_string()
    } else {
        match preview {
            "/-" => "Biểu cảm".to_string(),
            "[Hình ảnh]" => "Hình ảnh".to_string(),
            "[Link]" | "[Liên kết]" => "Liên kết".to_string(),
            other => other.to_string(),
        }
    };
    (call_icon, cleaned)
}

/// The second line of a row and the kind of call it reports (see [`sanitize_preview`]). `typing` is
/// the "đang nhập" text while someone types.
pub fn row_preview(thread: &Thread, locked: bool, typing: Option<String>) -> (Option<bool>, String) {
    if locked {
        return (None, "Cuộc trò chuyện đã ẩn · Nhập PIN để mở".to_string());
    }
    if let Some(typing) = typing {
        return (None, typing);
    }
    if thread.preview.is_empty() {
        return (None, if thread.is_group { "Nhóm trò chuyện" } else { "Chưa có tin nhắn" }.to_string());
    }
    let own = thread.messages.last().is_some_and(|m| m.is_outgoing);
    let source = crate::chat::resolve_thread_preview_source(&thread.preview, thread.messages.last());
    let recalled = source.trim() == "[Tin nhắn đã thu hồi]" || source.trim().starts_with("[Đã thu hồi]");
    let image_name = || {
        let lower = source.to_ascii_lowercase();
        [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"].iter().any(|ext| lower.ends_with(ext))
    };
    let shown = if own && recalled {
        "Tin nhắn đã được thu hồi"
    } else if source.starts_with("[Hình ảnh] ") && image_name() {
        "[Hình ảnh]"
    } else {
        &source
    };
    let (call, text) = sanitize_preview(shown);
    (call, if own && !text.starts_with("Bạn:") { format!("Bạn: {text}") } else { text })
}

/// The window title with the number of unread messages.
pub fn window_title(unread: usize) -> String {
    if unread > 0 {
        format!("({unread}) 1807zalo")
    } else {
        "1807zalo".to_string()
    }
}

/// Width the time and the pin and mute marks take at the right of a row's first line.
pub fn reserved_right(
    time_w: f32,
    is_pinned: bool,
    is_muted: bool,
) -> f32 {
    if !time_w.is_finite() || time_w <= 0.0 {
        return 14.0;
    }
    let pin_w = if is_pinned { 16.0 } else { 0.0 };
    let mute_w = if is_muted { 16.0 } else { 0.0 };
    9.0 + time_w + 10.0 + pin_w + mute_w + 6.0
}

/// How long notifications of a conversation can be muted, in seconds from `now`; -1 is until they
/// are turned on again.
pub fn mute_choices(now: i64) -> [(&'static str, i64); 4] {
    const DAY: i64 = 86_400;
    let morning = (DAY - now % DAY + 8 * 3600) % DAY;
    let morning = if morning < 600 { morning + DAY } else { morning };
    [
        ("Trong 1 giờ", 3600),
        ("Trong 4 giờ", 14_400),
        ("Cho đến 8:00 AM", morning),
        ("Cho đến khi được mở lại", -1),
    ]
}
