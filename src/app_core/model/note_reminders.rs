//! The popup for a note or task that is due: which one is shown, for how long, and what follows
//! from opening it or putting it off.

use chrono::{NaiveDateTime, TimeZone};

use std::collections::HashSet;

use crate::note_reminder_work::{ReminderJob, ReminderPreview, ReminderRequest, ReminderWork};
use crate::note_reminders::{NoteReminderClaim, ReminderTarget};
use crate::ui_core::date_pick::day_word;
use crate::ui_core::task_board::Snooze;

/// Seconds the popup stays when nobody touches it.
const SHOWN_FOR: f64 = 6.5;

pub struct ReminderPopup {
    pub request: ReminderRequest,
    pub preview: ReminderPreview,
    /// When it was shown, or last kept open.
    pub shown_at: f64,
}

/// "Mở công việc" or "Mở ghi chú".
pub fn open_label(target: ReminderTarget) -> &'static str {
    match target {
        ReminderTarget::Task => "Mở công việc",
        ReminderTarget::Note => "Mở ghi chú",
    }
}

impl ReminderPopup {
    pub fn is_task(&self) -> bool {
        self.preview.claim.target == ReminderTarget::Task
    }

    pub fn open_label(&self) -> &'static str {
        open_label(self.preview.claim.target)
    }

    pub fn heading(&self) -> &'static str {
        if self.is_task() {
            "Bạn có công việc đến hạn"
        } else {
            "Bạn có ghi chú đến hạn"
        }
    }

    /// Whether it is about something of the conversations `hidden`, and must not say what.
    pub fn is_from(&self, hidden: &HashSet<String>) -> bool {
        self.preview.conversations.iter().any(|id| hidden.contains(id))
    }

    /// The bold line; `simple` popups do not say what is due.
    pub fn title(&self, simple: bool) -> &str {
        if simple {
            self.heading()
        } else if self.preview.title.trim().is_empty() {
            "Ghi chú không có tiêu đề"
        } else {
            &self.preview.title
        }
    }

    /// The job that reads what the popup is about.
    pub fn open_job(&self) -> ReminderJob {
        let id = self.preview.claim.item_id;
        if self.is_task() {
            ReminderJob::OpenTask(id)
        } else {
            ReminderJob::Open(id)
        }
    }
}

#[derive(Default)]
pub struct Reminders {
    pub work: ReminderWork,
    identity: Option<(String, u64)>,
    pub popup: Option<ReminderPopup>,
    pub error: String,
    suspended: bool,
    /// Reminders put off with "Để sau …" and when to show them again, while the app runs.
    snoozed: Vec<(i64, ReminderPreview)>,
}

impl Reminders {
    /// Notes or tasks changed: what is being read may be outdated.
    pub fn invalidate(&mut self) {
        self.work.invalidate();
        self.popup = None;
    }

    /// The session ends.
    pub fn leave_account(&mut self) {
        self.work.reset();
        self.popup = None;
        self.identity = None;
        self.error.clear();
    }

    /// Whether reminders cannot be shown now. Stopping drops the one that is open.
    pub fn suspend(&mut self, suspended: bool) {
        if suspended && !self.suspended {
            self.close();
        }
        self.suspended = suspended;
    }

    /// The request to look for due reminders; `None` while the last one is on its way. The
    /// caller sets [`ReminderWork::polling`] once it is sent.
    pub fn poll(&mut self, account: &str, epoch: u64) -> Option<ReminderRequest> {
        let identity = (account.to_owned(), epoch);
        if self.identity.as_ref() != Some(&identity) {
            self.work.reset();
            self.popup = None;
            self.identity = Some(identity);
        }
        (!self.work.polling).then(|| self.work.request(account, epoch))
    }

    /// `job` came back, with an error or not.
    pub fn answered(&mut self, job: &ReminderJob, now: f64) {
        match job {
            ReminderJob::Poll => self.work.polling = false,
            ReminderJob::Open(_) | ReminderJob::OpenTask(_) => {
                self.work.opening = false;
                if let Some(popup) = self.popup.as_mut() {
                    popup.shown_at = now;
                }
            }
            ReminderJob::Acknowledge(claim) => self.work.finish_ack(claim),
        }
    }

    /// Whether the popup is about something from the conversations `hidden`.
    pub fn popup_is_from(&self, hidden: &std::collections::HashSet<String>) -> bool {
        self.popup.as_ref().is_some_and(|popup| popup.is_from(hidden))
    }

    /// Whether the user still waits for `id` to open.
    pub fn waits_for(&self, request: &ReminderRequest, target: ReminderTarget, id: Option<i64>) -> bool {
        self.work.activation(request).filter(|claim| claim.target == target).map(|claim| claim.item_id) == id
    }

    /// Keep the popup on what the user opens until it is open, also after an answer took it away.
    pub fn restore_popup(&mut self, account: &str, epoch: u64, now: f64) {
        let request = self.work.request(account, epoch);
        let Some(claim) = self.work.activation(&request).filter(|_| self.popup.is_none()).cloned() else {
            return;
        };
        let title = format!("{} đã nhắc", open_label(claim.target));
        let preview = ReminderPreview { title, claim, body: String::new(), due_at_ms: None, conversations: Vec::new() };
        self.popup = Some(ReminderPopup { request, preview, shown_at: now });
    }

    /// Whether `popup` was there long enough.
    pub fn is_over(&self, popup: &ReminderPopup, now: f64) -> bool {
        self.work.activation(&popup.request).is_none() && !self.work.opening && now - popup.shown_at >= SHOWN_FOR
    }

    /// What the popup was about is open, or gone.
    pub fn finish(&mut self) {
        self.work.cancel_activation();
        self.popup = None;
    }

    /// The popup is closed: forget it and the reads on their way.
    pub fn close(&mut self) {
        self.work.cancel_activation();
        self.invalidate();
    }

    /// Put `popup`, which is taken off the screen, off until `choice`. Gives back what the user
    /// is told.
    pub fn snooze(&mut self, popup: &ReminderPopup, choice: Snooze, now: NaiveDateTime) -> String {
        let until = choice.until(now);
        let at = chrono::Local.from_local_datetime(&until).earliest().map_or_else(
            || chrono::Utc::now().timestamp_millis().saturating_add(15 * 60 * 1000),
            |moment| moment.timestamp_millis(),
        );
        self.snoozed.push((at, popup.preview.clone()));
        self.close();
        let day = if until.date() == now.date() {
            String::new()
        } else {
            format!(" {}", day_word(until.date(), now.date()).to_lowercase())
        };
        format!("Sẽ nhắc lại lúc {}{day} khi ứng dụng còn chạy.", until.format("%H:%M"))
    }

    /// Show a reminder put off until `wall_ms` or before. Returns whether to look again later.
    pub fn wake_snoozed(&mut self, account: &str, epoch: u64, wall_ms: i64, now: f64) -> bool {
        if self.snoozed.is_empty() || self.suspended || self.popup.is_some() {
            return false;
        }
        self.snoozed.retain(|(_, preview)| preview.claim.account_id == account);
        if let Some(index) = self.snoozed.iter().position(|(at, _)| *at <= wall_ms) {
            let (_, preview) = self.snoozed.remove(index);
            let request = self.work.request(account, epoch);
            self.popup = Some(ReminderPopup { request, preview, shown_at: now });
        }
        true
    }

    /// Whether `claim` still has to be shown, or only its receipt is missing.
    pub fn needs_display(&self, claim: &NoteReminderClaim) -> bool {
        self.work.needs_display(claim)
    }
}
