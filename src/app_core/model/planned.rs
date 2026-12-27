//! Scheduled messages and message reminders of the account on screen.

use crate::account_manager::AccountStamp;
use crate::app_core::worker::WorkerCmd;
use crate::message_reminder_ack::ReminderAcks;
use crate::scheduler::{format_reminder_time, format_schedule_time, ScheduledMessage};
use crate::store::ReminderItem;
use crate::store_reads::{announces_auto_send, StoreReadKind};
use crate::store_writes::{StoreWriteKind, StoreWritten};
use crate::ui_core::toast::ToastKind;

/// Told when a message went out by itself.
pub const SENT_BY_ITSELF: &str = "⏰ Đã gửi tự động tin nhắn hẹn giờ / nhắc hẹn";
/// Told while the last change is still being written.
pub const STILL_WRITING: &str = "Đang lưu thao tác trước. Hãy thử lại sau giây lát.";
pub const NO_TEXT: &str = "Vui lòng nhập nội dung tin nhắn trước khi hẹn giờ";
pub const NOTHING_TO_SEND: &str = "Không tìm thấy tin nhắn có thể gửi";
pub const CANNOT_SEND: &str = "Chưa gửi được lúc này. Tin vẫn nằm trong danh sách chờ, hãy thử lại.";
pub const SENDING_NOW: &str = "Đang gửi ngay tin nhắn hẹn giờ…";
pub const PICK_TIME: &str = "🕒 Chọn mốc thời gian để đặt nhắc hẹn";
/// Told in place of what a reminder is about while the app is locked.
pub const REMINDER_HIDDEN: &str = "⏰ Bạn có nhắc hẹn đến hạn";
pub const REMINDER_THREAD_GONE: &str = "Hội thoại của tin nhắc không còn trong danh sách";

#[derive(Default)]
pub struct Planned {
    pub scheduled_items: Vec<ScheduledMessage>,
    pub reminder_items: Vec<ReminderItem>,
    /// Reminders whose time came, until the user looked at them.
    pub reminder_due_pending: Vec<ReminderItem>,
    /// Reminders the worker handed over, told back once they are really on the screen.
    pub reminder_acks: ReminderAcks,
}

impl Planned {
    /// The list was read again as asked by `kind`. Returns whether a message went out by itself.
    pub fn scheduled_came(&mut self, kind: &StoreReadKind, rows: Vec<ScheduledMessage>) -> bool {
        let sent = announces_auto_send(kind, self.scheduled_items.len(), rows.len());
        self.scheduled_items = rows;
        sent
    }

    /// Messages that wait to be sent to a conversation: how many, and the first of them.
    pub fn waiting_for(&self, thread_id: &str) -> Option<(usize, &ScheduledMessage)> {
        let mut waiting = self.scheduled_items.iter().filter(|item| item.thread_id == thread_id);
        let first = waiting.next()?;
        Some((1 + waiting.count(), first))
    }

    /// The time of reminders came. Returns what to tell, or `None` when all were told before.
    pub fn came_due(&mut self, origin: AccountStamp, items: Vec<ReminderItem>) -> Option<String> {
        let ids: Vec<i64> = items.iter().map(|item| item.id).collect();
        self.reminder_acks.claimed(origin, &ids);
        let known = |all: &[ReminderItem], id| all.iter().any(|item| item.id == id);
        let new: Vec<ReminderItem> =
            items.into_iter().filter(|item| !known(&self.reminder_due_pending, item.id)).collect();
        let told = format!("⏰ Nhắc tin: {}{} — bấm vào đây để xem", start_of(new.first()?, 80), others(new.len()));
        for item in new {
            let same = |other: &ReminderItem| {
                (&other.thread_id, &other.msg_id, other.due_at) == (&item.thread_id, &item.msg_id, item.due_at)
            };
            if !self.reminder_due_pending.iter().any(same) {
                self.reminder_due_pending.push(item);
            }
        }
        Some(told)
    }

    /// Text and button of the notice about reminders whose time came.
    pub fn due_notice(&self) -> Option<(String, String)> {
        let count = self.reminder_due_pending.len();
        let text = format!("⏰ Nhắc tin: {}{}", start_of(self.reminder_due_pending.first()?, 90), others(count));
        let button = if count > 1 { format!("Xem ngay ({count} nhắc)") } else { "Xem ngay".to_owned() };
        Some((text, button))
    }

    /// The notice was on the screen of `uin` in a frame (`drawn`): tell the worker which reminders
    /// need not come again.
    pub fn notice_drawn(&mut self, drawn: bool, uin: &str, epoch: u64) -> Option<WorkerCmd> {
        let shown: Vec<i64> = self.reminder_due_pending.iter().map(|item| item.id).collect();
        let (origin, ids) = self.reminder_acks.take_drawn(drawn, &shown, uin, epoch)?;
        Some(WorkerCmd::AckReminders { origin, ids })
    }

    /// The user went to the message of a reminder.
    pub fn looked_at(&mut self, thread_id: &str, msg_id: &str) {
        self.reminder_due_pending.retain(|item| !(item.thread_id == thread_id && item.msg_id == msg_id));
    }

    /// The person `from` is listed as `to` now.
    pub fn follow(&mut self, from: &str, to: &str) {
        let reminders = self.reminder_items.iter_mut().chain(&mut self.reminder_due_pending);
        let scheduled = self.scheduled_items.iter_mut().map(|item| &mut item.thread_id);
        let ids = reminders.map(|item| &mut item.thread_id).chain(scheduled);
        ids.filter(|id| *id == from).for_each(|id| to.clone_into(id));
    }

    /// A conversation was deleted.
    pub fn forget_thread(&mut self, thread_id: &str) {
        self.reminder_due_pending.retain(|item| item.thread_id != thread_id);
    }
}

fn start_of(item: &ReminderItem, chars: usize) -> String {
    item.text_preview.chars().take(chars).collect()
}

fn others(count: usize) -> String {
    if count > 1 {
        format!(" (+{} nhắc khác)", count - 1)
    } else {
        String::new()
    }
}

/// What a reminder keeps of the text of its message.
pub fn reminder_preview(text: &str) -> String {
    if text.trim().is_empty() {
        return "[Tin nhắn không có text]".to_owned();
    }
    text.chars().take(140).collect()
}

/// Text to schedule as a reminder of a message, for a box that is empty.
pub fn reminder_message(text: &str) -> String {
    match text.trim() {
        "" => "⏰ [Nhắc hẹn] Kiểm tra lại tin nhắn".to_owned(),
        text => format!("⏰ [Nhắc hẹn] {text}"),
    }
}

/// What a finished write asks of the frontend besides telling the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterWrite {
    Nothing,
    /// Read the scheduled messages again.
    Scheduled,
    /// The same, and `text` was stored, in place of the waiting `id` if any: the box may let go of it.
    ScheduleStored {
        id: Option<i64>,
        text: String,
    },
    /// The same, but the message that was changed no longer waits.
    ScheduleGone(i64),
    /// Read the reminders again; the one about this message was stored.
    ReminderStored {
        thread_id: String,
        msg_id: String,
    },
}

/// What came of a schedule or reminder write. `None` for any other write.
pub fn written(kind: StoreWriteKind, result: Result<StoreWritten, String>) -> Option<(String, ToastKind, AfterWrite)> {
    Some(match (kind, result) {
        (StoreWriteKind::ScheduleAdd { thread_name, deliver_at, text, .. }, Ok(_)) => {
            let when = format_schedule_time(deliver_at);
            let told = format!("✅ Đã hẹn giờ gửi tới {thread_name} lúc {when}");
            (told, ToastKind::Info, AfterWrite::ScheduleStored { id: None, text })
        }
        (StoreWriteKind::ScheduleAdd { .. }, Err(error)) => {
            (format!("⚠️ Lỗi đặt lịch hẹn giờ: {error}"), ToastKind::Error, AfterWrite::Nothing)
        }
        (StoreWriteKind::ScheduleUpdate { id, deliver_at, text, .. }, Ok(StoreWritten::ScheduleUpdated(true))) => {
            let told = format!("✅ Đã cập nhật lịch gửi lúc {}", format_schedule_time(deliver_at));
            (told, ToastKind::Info, AfterWrite::ScheduleStored { id: Some(id), text })
        }
        (StoreWriteKind::ScheduleUpdate { id, .. }, Ok(_)) => {
            let told = "⚠️ Không thể cập nhật: tin nhắn đang gửi hoặc không còn trong hàng đợi.";
            (told.to_owned(), ToastKind::Warning, AfterWrite::ScheduleGone(id))
        }
        (StoreWriteKind::ScheduleUpdate { .. }, Err(error)) => {
            (format!("⚠️ Lỗi cập nhật lịch hẹn: {error}"), ToastKind::Error, AfterWrite::Nothing)
        }
        (StoreWriteKind::ScheduleCancel { .. }, result) => {
            let told = match result {
                Ok(StoreWritten::ScheduleCancelled(true)) => "Đã hủy tin nhắn hẹn giờ".to_owned(),
                Ok(_) => "Không tìm thấy tin nhắn có thể hủy".to_owned(),
                Err(error) => error,
            };
            (told, ToastKind::Info, AfterWrite::Scheduled)
        }
        (StoreWriteKind::ReminderAdd { thread_id, msg_id, due_at, now_sec, .. }, Ok(_)) => {
            let told = format!("⏰ Sẽ nhắc lại lúc {}", format_reminder_time(due_at, now_sec));
            (told, ToastKind::Info, AfterWrite::ReminderStored { thread_id, msg_id })
        }
        (StoreWriteKind::ReminderAdd { .. }, Err(error)) => {
            (format!("⚠️ {error}"), ToastKind::Warning, AfterWrite::Nothing)
        }
        (StoreWriteKind::GroupNote { .. } | StoreWriteKind::Script(_), _) => return None,
    })
}
