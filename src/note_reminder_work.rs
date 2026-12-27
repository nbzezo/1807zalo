//! Account-scoped reminder delivery jobs and runtime display receipts.
use std::collections::{HashMap, HashSet};

use crate::{
    note_image_work::{ImagePermit, ImageWork},
    note_reminders::{NoteReminderClaim, ReminderTarget},
    personal_notes::{PersonalNote, PersonalNotes},
    personal_tasks::{PersonalTask, PersonalTasks},
    store::MessageStore,
};
use anyhow::{bail, Result};

#[derive(Clone)]
pub struct ReminderRequest {
    pub account: String,
    pub epoch: u64,
    pub permit: ImagePermit,
}

impl ReminderRequest {
    pub fn matches(&self, account: &str, epoch: u64, logged_in: bool, switching: bool) -> bool {
        logged_in
            && !switching
            && self.account == account
            && self.epoch == epoch
            && !self.permit.is_cancelled()
    }
}

#[derive(Clone)]
pub enum ReminderJob {
    Poll,
    Acknowledge(NoteReminderClaim),
    Open(i64),
    OpenTask(i64),
}

#[derive(Clone)]
pub struct ReminderPreview {
    pub claim: NoteReminderClaim,
    pub title: String,
    pub body: String,
    /// The task's deadline or the note's reminder time, for "Hạn 17:00 hôm nay".
    pub due_at_ms: Option<i64>,
    /// Where it comes from, to say nothing of a hidden conversation.
    pub conversations: Vec<String>,
}

pub enum ReminderReply {
    Pending(Vec<ReminderPreview>),
    Acknowledged(NoteReminderClaim, bool),
    Opened(Option<PersonalNote>),
    OpenedTask(Option<PersonalTask>),
}

impl ReminderJob {
    /// The caller opens the owner's database off-thread. Fake stores may be unbound in tests.
    pub fn execute(
        self,
        store: &MessageStore,
        request: &ReminderRequest,
        now_ms: i64,
    ) -> Result<ReminderReply> {
        if request.permit.is_cancelled()
            || store
                .backup_account
                .as_deref()
                .is_some_and(|a| a != request.account)
        {
            bail!("Lượt nhắc ghi chú không còn hợp lệ.");
        }
        let notes = PersonalNotes::new(&store.conn, &request.account)?;
        match self {
            Self::Poll => {
                let mut pending = Vec::new();
                for claim in notes.claim_due_reminders(now_ms, &chrono::Local)? {
                    if request.permit.is_cancelled() {
                        bail!("Đã dừng đọc lịch nhắc.");
                    }
                    if let Some(note) = notes.load_reminder_delivery(&claim)? {
                        pending.push(ReminderPreview {
                            claim,
                            title: note.title.chars().take(100).collect(),
                            body: note.body.chars().take(240).collect(),
                            due_at_ms: note.reminder.as_ref().map(|reminder| reminder.due_at_ms),
                            conversations: note.conversations().map(str::to_owned).collect(),
                        });
                    }
                }
                let tasks = PersonalTasks::new(&store.conn, &request.account)?;
                for claim in tasks.claim_due_reminders(now_ms, &chrono::Local)? {
                    if request.permit.is_cancelled() {
                        bail!("Đã dừng đọc lịch nhắc");
                    }
                    if let Some(task) = tasks.load_reminder_delivery(&claim)? {
                        pending.push(ReminderPreview {
                            claim,
                            title: task.content.title.chars().take(100).collect(),
                            body: task.content.description.chars().take(240).collect(),
                            due_at_ms: task.content.due_at_ms.or(task.content.start_at_ms),
                            conversations: conversations_around(&tasks, task)?,
                        });
                    }
                }
                Ok(ReminderReply::Pending(pending))
            }
            Self::Acknowledge(claim) => {
                let changed = match claim.target {
                    ReminderTarget::Note => notes.acknowledge_reminder(&claim, now_ms)?,
                    ReminderTarget::Task => PersonalTasks::new(&store.conn, &request.account)?
                        .acknowledge_reminder(&claim, now_ms)?,
                };
                Ok(ReminderReply::Acknowledged(claim, changed))
            }
            Self::OpenTask(id) => Ok(ReminderReply::OpenedTask(
                PersonalTasks::new(&store.conn, &request.account)?.load(id)?,
            )),
            Self::Open(id) => Ok(ReminderReply::Opened(
                notes.load(id)?.filter(|n| n.deleted_at_ms.is_none()),
            )),
        }
    }
}

/// The conversations `task` and the tasks it lies inside come from.
fn conversations_around(tasks: &PersonalTasks<'_>, task: crate::personal_tasks::PersonalTask) -> Result<Vec<String>> {
    let (mut found, mut seen, mut next) = (Vec::new(), std::collections::HashSet::new(), Some(task));
    while let Some(task) = next {
        found.extend(task.conversations().into_iter().map(str::to_owned));
        let parent = task.content.parent_id.filter(|id| seen.insert(*id));
        next = parent.map(|id| tasks.load(id)).transpose()?.flatten();
    }
    Ok(found)
}

#[derive(Default)]
pub struct ReminderWork {
    work: ImageWork,
    pub polling: bool,
    pub opening: bool,
    displayed: HashMap<(ReminderTarget, i64), NoteReminderClaim>,
    acknowledging: HashSet<(ReminderTarget, i64)>,
    activation: Option<(String, u64, NoteReminderClaim)>,
}

impl ReminderWork {
    pub fn request(&self, account: &str, epoch: u64) -> ReminderRequest {
        ReminderRequest {
            account: account.into(),
            epoch,
            permit: self.work.permit(),
        }
    }

    /// Invalidate reads after a local mutation but retain successful runtime display receipts.
    pub fn invalidate(&mut self) {
        self.work.reset();
        self.polling = false;
        self.opening = false;
        self.acknowledging.clear();
    }

    pub fn reset(&mut self) {
        self.invalidate();
        self.displayed.clear();
        self.cancel_activation();
    }

    pub fn begin_activation(
        &mut self,
        request: &ReminderRequest,
        claim: &NoteReminderClaim,
    ) -> bool {
        if request.permit.is_cancelled()
            || request.account != claim.account_id
            || self.displayed.get(&(claim.target, claim.item_id)) != Some(claim)
        {
            return false;
        }
        self.activation = Some((request.account.clone(), request.epoch, claim.clone()));
        true
    }

    /// Retain only the explicit target across save failures; every retry needs a fresh read.
    pub fn activation(&self, request: &ReminderRequest) -> Option<&NoteReminderClaim> {
        self.activation
            .as_ref()
            .filter(|(account, epoch, _)| request.matches(account, *epoch, true, false))
            .map(|(_, _, claim)| claim)
    }

    pub fn cancel_activation(&mut self) {
        self.activation = None;
    }

    pub fn needs_display(&self, claim: &NoteReminderClaim) -> bool {
        !self
            .displayed
            .get(&(claim.target, claim.item_id))
            .is_some_and(|old| old.delivery_id >= claim.delivery_id)
    }

    /// Call only from the display surface's successful rendering callback.
    pub fn displayed(&mut self, claim: &NoteReminderClaim) {
        if self.needs_display(claim) {
            self.displayed
                .insert((claim.target, claim.item_id), claim.clone());
        }
    }

    pub fn begin_ack(&mut self, claim: &NoteReminderClaim) -> bool {
        self.displayed.get(&(claim.target, claim.item_id)) == Some(claim)
            && self.acknowledging.insert((claim.target, claim.delivery_id))
    }

    pub fn finish_ack(&mut self, claim: &NoteReminderClaim) {
        self.acknowledging
            .remove(&(claim.target, claim.delivery_id));
    }
}
