//! Pure parsing of call log messages (`📞 Cuộc gọi …` / `📹 Cuộc gọi video …`) into what the
//! one-row call card shows.

use crate::sync_proto::parse_colon_duration_secs;

/// How the call ended; drives the card colour and which "call again" button it offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallOutcome {
    /// Incoming call nobody picked up.
    Missed,
    /// The two sides talked.
    Ended,
    /// Cancelled, declined, busy or unanswered.
    NotConnected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallCardView {
    pub title: String,
    /// Second line without the time: duration, or call kind and direction.
    pub summary: String,
    /// Full reason when the title cannot carry it.
    pub detail: Option<String>,
    pub is_video: bool,
    pub is_incoming: bool,
    pub outcome: CallOutcome,
    /// How long the call was, where the text tells it.
    pub secs: Option<u64>,
}

impl CallCardView {
    /// Second line of the card, ending with the message time when there is one.
    #[must_use]
    pub fn subtitle(&self, time: &str) -> String {
        if time.is_empty() {
            self.summary.clone()
        } else {
            format!("{} · {time}", self.summary)
        }
    }

    /// What an ended call says as an event of the conversation. The other outcomes keep their card
    /// with its button to call again.
    #[must_use]
    pub fn event_text(&self) -> Option<String> {
        (self.outcome == CallOutcome::Ended).then(|| match self.secs {
            Some(_) => format!("{} đã kết thúc: {}", self.title, self.summary),
            None => format!("{} đã kết thúc", self.title),
        })
    }
}

/// Raw message fields the card is derived from.
#[derive(Debug, Clone, Copy, Default)]
pub struct CallLogSource<'a> {
    pub id: &'a str,
    /// Message text without the anti-recall prefix.
    pub text: &'a str,
    pub is_outgoing: bool,
    pub link_title: Option<&'a str>,
    pub link_desc: Option<&'a str>,
}

/// Detect whether a message is a voice/video call log entry and parse it.
#[must_use]
pub fn parse_call_log(src: &CallLogSource<'_>) -> Option<CallCardView> {
    let raw = src.text.trim();
    let colon_secs = parse_colon_duration_secs(raw);
    let is_legacy_bubble = src.link_title == Some("sendBubbleMessage")
        || (src
            .link_desc
            .is_some_and(|d| matches!(d.trim(), "Cuộc gọi" | "Cuộc gọi thoại" | "Cuộc gọi video"))
            && (raw.is_empty() || colon_secs.is_some()));
    let is_call_text = matches!(raw, "Cuộc gọi" | "Bạn đã hủy" | "Bạn bị nhỡ")
        || [
            "📞",
            "📹",
            "Cuộc gọi đi",
            "Cuộc gọi đến",
            "Cuộc gọi thoại",
            "Cuộc gọi video",
        ]
        .iter()
        .any(|prefix| raw.starts_with(prefix));
    if !src.id.starts_with("call_") && !is_call_text && !is_legacy_bubble {
        return None;
    }

    // The reason after the dash is free text: it must not decide kind or direction.
    let (head, reason) = match raw.split_once(" — ").or_else(|| raw.split_once(" - ")) {
        Some((head, reason)) => (head, reason.trim()),
        None => (raw, ""),
    };
    let head = head.to_lowercase();
    // Older imports stored "Cuộc gọi thoại/video" when the kind was unknown.
    let is_video = head.starts_with('📹')
        || head.replace("thoại/video", "").contains("video")
        || src
            .link_desc
            .is_some_and(|d| d.to_lowercase().contains("video"));

    let says_missed = head.contains("nhỡ");
    let says_declined = head.contains("(đã từ chối)");
    let says_out = ["gọi đi", "gọi thoại đi", "gọi video đi"]
        .iter()
        .any(|s| head.contains(s));
    let says_in = ["gọi đến", "gọi thoại đến", "gọi video đến"]
        .iter()
        .any(|s| head.contains(s));
    let is_incoming =
        says_in || says_missed || (!says_out && raw != "Bạn đã hủy" && !src.is_outgoing);

    let secs = head
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once("s)"))
        .and_then(|(n, _)| n.trim().parse::<u64>().ok())
        .or(colon_secs);
    let connected = reason.is_empty()
        && !says_missed
        && !says_declined
        && match secs {
            Some(s) => s > 0,
            None => {
                !raw.is_empty()
                    && raw != "Bạn đã hủy"
                    && (src.is_outgoing || raw != "Cuộc gọi")
            }
        };

    let kind = if is_video { "video" } else { "thoại" };
    let direction = if is_incoming { "đến" } else { "đi" };
    let short_kind = if is_video { "Video" } else { "Thoại" };

    let (outcome, title, detail) = if connected {
        (CallOutcome::Ended, format!("Cuộc gọi {kind} {direction}"), None)
    } else if is_incoming {
        if says_declined || reason.to_lowercase().contains("bạn đã từ chối") {
            (CallOutcome::NotConnected, "Bạn đã từ chối".to_string(), None)
        } else {
            (CallOutcome::Missed, "Cuộc gọi nhỡ".to_string(), None)
        }
    } else {
        let cancelled = raw.is_empty() || raw == "Bạn đã hủy" || reason == "Bạn đã hủy";
        let (title, detail) = if cancelled {
            ("Bạn đã hủy", None)
        } else if says_declined {
            ("Người nhận từ chối", None)
        } else {
            outgoing_failure(reason)
        };
        (CallOutcome::NotConnected, title.to_string(), detail)
    };
    let summary = match outcome {
        CallOutcome::Ended => {
            secs.map_or_else(|| "Đã kết thúc".to_string(), format_call_duration)
        }
        CallOutcome::Missed => short_kind.to_string(),
        CallOutcome::NotConnected => format!("{short_kind} {direction}"),
    };

    Some(CallCardView {
        title,
        summary,
        detail,
        is_video,
        is_incoming,
        outcome,
        secs,
    })
}

/// Call log text written when this side hangs up. An outgoing call nobody has answered yet was
/// cancelled by the user, not left unanswered by the peer.
#[must_use]
pub fn own_hangup_text(is_caller: bool, is_video: bool, is_connected: bool, secs: u64) -> String {
    let head = match (is_caller, is_video) {
        (true, true) => "📹 Cuộc gọi video đi",
        (true, false) => "📞 Cuộc gọi đi",
        (false, true) => "📹 Cuộc gọi video đến",
        (false, false) => "📞 Cuộc gọi đến",
    };
    if is_caller && !is_connected {
        format!("{head} (0s) — Bạn đã hủy")
    } else {
        format!("{head} ({secs}s)")
    }
}

/// Short title for an outgoing call that never connected, plus the full reason when the title
/// would hide something (server errors, dropped connections).
fn outgoing_failure(reason: &str) -> (&'static str, Option<String>) {
    let lower = reason.to_lowercase();
    let busy = lower.contains("bận");
    let declined = lower.contains("từ chối");
    if lower.contains("gián đoạn") {
        ("Cuộc gọi không thành", Some(reason.to_string()))
    } else if busy && declined {
        ("Máy bận hoặc từ chối", None)
    } else if busy {
        ("Người nhận bận", None)
    } else if lower.contains("người nhận từ chối") {
        ("Người nhận từ chối", None)
    } else if lower.is_empty() || lower.contains("không nghe") || lower.contains("không trả lời")
    {
        ("Không nghe máy", None)
    } else {
        ("Cuộc gọi không thành", Some(reason.to_string()))
    }
}

fn format_call_duration(secs: u64) -> String {
    match secs {
        0..=59 => format!("{secs} giây"),
        60..=3599 => format!("{} phút {} giây", secs / 60, secs % 60),
        _ => format!("{} giờ {} phút", secs / 3600, (secs % 3600) / 60),
    }
}
