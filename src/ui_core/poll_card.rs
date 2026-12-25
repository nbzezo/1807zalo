//! State and wording of a group poll card.

use std::collections::HashMap;

use crate::poll::PollDetail;

/// Per-poll UI state, keyed by poll id in `ZaloGuiApp::polls`.
#[derive(Debug, Default)]
pub struct PollCardState {
    pub detail: Option<PollDetail>,
    pub loading: bool,
    pub error: Option<String>,
    /// Selection being edited; `None` shows the user's current votes.
    pub draft: Option<Vec<i64>>,
    pub voting: bool,
    /// Newest poll event timestamp the loaded detail reflects. A newer vote or create event
    /// in the conversation triggers a refetch, which keeps counts live.
    pub seen_event_ts: i64,
}

impl PollCardState {
    /// The selection the card shows: the draft, else the user's votes.
    pub fn shown_selection(&self, my_uid: &str) -> Vec<i64> {
        match (&self.draft, &self.detail) {
            (Some(d), _) => d.clone(),
            (None, Some(detail)) => detail.my_choices(my_uid),
            (None, None) => Vec::new(),
        }
    }

    /// Whether the card needs a (re)fetch for a conversation whose newest event of this
    /// poll is at `latest_event_ts`.
    pub fn needs_fetch(&self, latest_event_ts: i64) -> bool {
        if self.loading || self.voting {
            return false;
        }
        if self.detail.is_none() && self.error.is_none() {
            return true;
        }
        // After an error, only a newer poll event retries on its own; the card offers a
        // manual retry otherwise.
        latest_event_ts > self.seen_event_ts
    }
}

/// What the user did on a card this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PollCardAction {
    Fetch,
    Toggle(i64),
    Submit(Vec<i64>),
    CancelDraft,
}

const VOTER_PREVIEW: usize = 3;

/// Who voted for an option: up to three names, then how many more.
pub fn voter_line(uids: &[String], names: &HashMap<String, String>, my_uid: &str) -> String {
    let label = |uid: &String| -> String {
        if !my_uid.is_empty() && uid == my_uid {
            "Bạn".to_string()
        } else {
            names
                .get(uid)
                .cloned()
                .unwrap_or_else(|| "Thành viên".into())
        }
    };
    let shown: Vec<String> = uids.iter().take(VOTER_PREVIEW).map(label).collect();
    let rest = uids.len().saturating_sub(VOTER_PREVIEW);
    if rest > 0 {
        format!("{} và {rest} người khác", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

fn format_deadline(ms: i64) -> String {
    crate::clock::local_datetime(ms)
        .map(|t| t.format("%H:%M %d/%m/%Y").to_string())
        .unwrap_or_default()
}

/// Rules of the poll in one line, or `None` for an ordinary poll.
pub fn flags_line(detail: &PollDetail) -> Option<String> {
    let mut flags: Vec<String> = Vec::new();
    if detail.allow_multi_choices {
        flags.push("Chọn nhiều phương án".into());
    }
    if detail.is_anonymous {
        flags.push("Bình chọn ẩn danh".into());
    }
    if detail.expired_time > 0 {
        flags.push(format!("Kết thúc lúc {}", format_deadline(detail.expired_time)));
    }
    (!flags.is_empty()).then(|| flags.join(" · "))
}

/// Participation line under the options; `hidden` while the results wait for the user's vote.
pub fn summary(detail: &PollDetail, hidden: bool) -> String {
    let (voters, votes) = (detail.voter_count(), detail.vote_total());
    if hidden {
        "Bình chọn để xem kết quả".to_owned()
    } else if voters == 0 {
        "Chưa có ai bình chọn".to_owned()
    } else if detail.allow_multi_choices && votes != voters {
        format!("{voters} người bình chọn, {votes} lượt bình chọn")
    } else {
        format!("{voters} người bình chọn")
    }
}
