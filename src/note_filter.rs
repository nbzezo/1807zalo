//! Pure helpers for the notes board: secondary filters, the "edited" caption and manual
//! ordering. Kept outside `gui` so they can be tested without a window.

use chrono::{DateTime, Datelike, Local, TimeZone};

use crate::personal_notes::PersonalNote;

/// One toggle of the "Lọc" popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteFlag {
    Pinned,
    Reminder,
    Attachment,
    Checklist,
    FromMessage,
}

impl NoteFlag {
    pub const ALL: [NoteFlag; 5] = [
        NoteFlag::Pinned,
        NoteFlag::Reminder,
        NoteFlag::Attachment,
        NoteFlag::Checklist,
        NoteFlag::FromMessage,
    ];

    /// Vietnamese label shown in the filter popover.
    pub fn label(self) -> &'static str {
        match self {
            NoteFlag::Pinned => "Đã ghim",
            NoteFlag::Reminder => "Có nhắc",
            NoteFlag::Attachment => "Có tệp",
            NoteFlag::Checklist => "Có checklist",
            NoteFlag::FromMessage => "Từ tin nhắn",
        }
    }

    fn matches(self, note: &PersonalNote) -> bool {
        match self {
            NoteFlag::Pinned => note.pinned,
            NoteFlag::Reminder => note.reminder.is_some(),
            NoteFlag::Attachment => !note.attachments.is_empty(),
            NoteFlag::Checklist => !note.checklist.is_empty(),
            NoteFlag::FromMessage => {
                note.source.is_some()
                    || note.attachments.iter().any(|attachment| {
                        matches!(attachment, crate::personal_notes::NoteAttachment::Conversation { .. })
                    })
            }
        }
    }
}

/// Toggles of the "Lọc" popover; a note must match every toggle that is on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteFilter {
    on: Vec<NoteFlag>,
}

impl NoteFilter {
    pub fn is_on(&self, flag: NoteFlag) -> bool {
        self.on.contains(&flag)
    }

    pub fn set(&mut self, flag: NoteFlag, on: bool) {
        self.on.retain(|current| *current != flag);
        if on {
            self.on.push(flag);
        }
    }

    pub fn clear(&mut self) {
        self.on.clear();
    }

    /// Number shown on the "Lọc" button.
    pub fn active_count(&self) -> usize {
        self.on.len()
    }

    pub fn matches(&self, note: &PersonalNote) -> bool {
        self.on.iter().all(|flag| flag.matches(note))
    }
}

/// "Sửa 14:20" today, "Sửa 12/12" this year, "Sửa 12/12/2025" otherwise.
pub fn edited_caption(updated_at_ms: i64, now: DateTime<Local>) -> Option<String> {
    if updated_at_ms <= 0 {
        return None;
    }
    let at = Local.timestamp_millis_opt(updated_at_ms).single()?;
    let text = if at.date_naive() == now.date_naive() {
        at.format("%H:%M").to_string()
    } else if at.year() == now.year() {
        at.format("%d/%m").to_string()
    } else {
        at.format("%d/%m/%Y").to_string()
    };
    Some(format!("Sửa {text}"))
}

/// Move the item at `from` to `to` (both indexes into `ids`), returning the new order.
pub fn moved(ids: &[i64], from: usize, to: usize) -> Vec<i64> {
    let mut ids = ids.to_vec();
    if from < ids.len() {
        let id = ids.remove(from);
        ids.insert(to.min(ids.len()), id);
    }
    ids
}

/// Index a card moves to for Alt+arrow: ±1 along the row, ±`columns` across rows, clamped
/// to the group. `None` when the move would not change the order.
pub fn keyboard_target(index: usize, len: usize, columns: usize, step: KeyStep) -> Option<usize> {
    if len == 0 || index >= len {
        return None;
    }
    let columns = columns.max(1);
    let target = match step {
        KeyStep::Previous => index.checked_sub(1)?,
        KeyStep::Next => index + 1,
        KeyStep::Up => index.saturating_sub(columns),
        KeyStep::Down => (index + columns).min(len - 1),
    };
    (target < len && target != index).then_some(target)
}

/// Direction of an Alt+arrow reorder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyStep {
    Previous,
    Next,
    Up,
    Down,
}

/// Sort keys for a reordered group, top first: `base`, `base - 1`, … so the group stays in
/// the same range as the edit times that order notes nobody has sorted yet.
pub fn renumbered(base: f64, count: usize) -> Vec<f64> {
    (0..count).map(|index| base - index as f64).collect()
}
