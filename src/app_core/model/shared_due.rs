//! Reminders of whole conversations whose time came: which one the small window in the corner
//! shows, for how long, and which are put off.

use std::collections::VecDeque;

use chrono::{NaiveDateTime, TimeZone};

use super::chat_tools::near_moment;
use crate::ui_core::date_pick::day_word;
use crate::ui_core::task_board::Snooze;

/// Seconds the window stays when nobody touches it: Zalo says it only once.
const SHOWN_FOR: f64 = 60.0;
/// Zalo can tell the same thing over two ways at about the same time.
const SAME_WITHIN_MS: i64 = 10 * 60 * 1000;
/// How many told ones are remembered.
const REMEMBERED: usize = 64;
/// Said in the place of the title when nothing may be told of the conversation.
pub const SECRET_TITLE: &str = "Bạn có nhắc hẹn đến giờ";
pub const OPEN: &str = "Mở trò chuyện";

/// A reminder that is due in a conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SharedDue {
    pub thread_id: String,
    /// Name of the conversation.
    pub place: String,
    pub title: String,
    pub start_ms: i64,
    /// How long before its time it is told. Empty when it is time.
    pub ahead: &'static str,
}

impl SharedDue {
    /// The bold line; `is_secret` ones do not say what they are about.
    pub fn title(&self, is_secret: bool) -> &str {
        match self.title.trim() {
            _ if is_secret => SECRET_TITLE,
            "" => "Nhắc hẹn không có tiêu đề",
            title => title,
        }
    }

    /// "Nhắc hẹn chung · Kinh doanh miền Nam · 08:30 hôm nay".
    pub fn about(&self, is_secret: bool, now: NaiveDateTime) -> String {
        let mut line = "Nhắc hẹn chung".to_owned();
        if !is_secret {
            line = format!("{line} · {}", self.place);
        }
        if let Some(at) = crate::clock::local_datetime(self.start_ms) {
            line = format!("{line} · {}", near_moment(at.naive_local(), now));
        }
        if !self.ahead.is_empty() {
            line = format!("{line} ({})", self.ahead);
        }
        line
    }

    /// The same in one line, for a short notice.
    pub fn notice(&self, is_secret: bool) -> String {
        if is_secret {
            return format!("⏰ {SECRET_TITLE}");
        }
        format!("⏰ {}: {}", self.place, self.title(false))
    }
}

pub struct SharedPopup {
    pub due: SharedDue,
    /// When it was shown, or last kept open.
    pub shown_at: f64,
}

#[derive(Default)]
pub struct SharedDues {
    pub popup: Option<SharedPopup>,
    /// Those that wait for the one on screen.
    waiting: VecDeque<SharedDue>,
    /// Put off with "Để sau …", and when to show them again while the app runs.
    snoozed: Vec<(i64, SharedDue)>,
    /// Told not long ago, and when.
    told: VecDeque<(i64, SharedDue)>,
}

impl SharedDues {
    /// `due` came at `wall_ms`. Returns whether it is news.
    pub fn is_news(&mut self, due: &SharedDue, wall_ms: i64) -> bool {
        self.told.retain(|(at, _)| (wall_ms - at).abs() < SAME_WITHIN_MS);
        if self.told.iter().any(|(_, told)| told == due) {
            return false;
        }
        self.told.push_back((wall_ms, due.clone()));
        if self.told.len() > REMEMBERED {
            self.told.pop_front();
        }
        true
    }

    /// Show `due`, or have it wait for the one that is on screen.
    pub fn show(&mut self, due: SharedDue, now: f64) {
        self.waiting.push_back(due);
        self.follow(now);
    }

    /// Show the next one when none is on screen.
    fn follow(&mut self, now: f64) {
        if self.popup.is_none() {
            self.popup = self.waiting.pop_front().map(|due| SharedPopup { due, shown_at: now });
        }
    }

    pub fn is_over(&self, now: f64) -> bool {
        self.popup.as_ref().is_some_and(|popup| now - popup.shown_at >= SHOWN_FOR)
    }

    /// The one on screen is done with.
    pub fn close(&mut self, now: f64) -> Option<SharedDue> {
        let closed = self.popup.take().map(|popup| popup.due);
        self.follow(now);
        closed
    }

    /// Put the one on screen off until `choice`. Gives back what the user is told.
    pub fn snooze(&mut self, choice: Snooze, local: NaiveDateTime, now: f64) -> Option<String> {
        let due = self.close(now)?;
        let until = choice.until(local);
        let at = chrono::Local.from_local_datetime(&until).earliest()?.timestamp_millis();
        self.snoozed.push((at, due));
        let day = if until.date() == local.date() {
            String::new()
        } else {
            format!(" {}", day_word(until.date(), local.date()).to_lowercase())
        };
        Some(format!("Sẽ nhắc lại lúc {}{day} khi ứng dụng còn chạy.", until.format("%H:%M")))
    }

    /// Show those that were put off until `wall_ms` or before.
    pub fn wake(&mut self, wall_ms: i64, now: f64) {
        let (awake, asleep) = std::mem::take(&mut self.snoozed).into_iter().partition(|(at, _)| *at <= wall_ms);
        self.snoozed = asleep;
        let awake: Vec<(i64, SharedDue)> = awake;
        self.waiting.extend(awake.into_iter().map(|(_, due)| due));
        self.follow(now);
    }

    /// Nothing is shown any more: the app is locked, or its notices are off.
    pub fn silence(&mut self) {
        self.popup = None;
        self.waiting.clear();
    }

    /// The conversation `thread_id` is gone.
    pub fn forget_thread(&mut self, thread_id: &str) {
        self.waiting.retain(|due| due.thread_id != thread_id);
        self.snoozed.retain(|(_, due)| due.thread_id != thread_id);
        if self.popup.as_ref().is_some_and(|popup| popup.due.thread_id == thread_id) {
            self.popup = None;
        }
    }
}
