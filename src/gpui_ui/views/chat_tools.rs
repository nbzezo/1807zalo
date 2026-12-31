//! The "+" of the message box, and what windows of their own ask of Zalo: polls, shared reminders,
//! bank accounts and what the account tells about itself.

use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use gpui::{Context, EventEmitter};

use super::composer::hand_over;
use super::thread_removal::ThreadAsk;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_bind::result_applies;
use crate::account_manager::{account_epoch, AccountStamp};
use crate::app_core::model::acquaintances::People;
use crate::app_core::model::chat_tools::{ReminderForm, POLLS_LOCKED};
use crate::app_core::model::fetched::Fetched;
use crate::app_core::model::inbox::is_hidden_locked;
use crate::app_core::model::shared_due::{SharedDue, SharedDues};
use crate::app_core::model::thread_info as info;
use crate::app_core::worker::WorkerCmd;
use crate::bank_card::BankCard;
use crate::group_admin::Rank;
use crate::linked_devices::LinkedDevices;
use crate::login::unix_now;
use crate::own_profile::OwnDetails;
use crate::shared_reminder::{ReminderDue, SharedReminder};
use crate::ui_core::lucide;
use crate::ui_core::poll_card::PollCardAction;
use crate::ui_core::task_board::Snooze;
use crate::zalo_tools::{Place, ToolDone, ToolJob, Trouble};

const NOT_SENT: &str = "Chưa gửi được yêu cầu. Hãy thử lại.";

/// A window of this part that is wanted.
#[derive(Clone)]
pub enum ToolAsk {
    Poll,
    Cards,
    Reminder(ReminderForm),
    Account,
    Question(Box<ToolQuestion>),
    /// The code of a bank account, large enough to be read by a phone.
    Code(BankCard),
    Profile,
    OwnCode,
}

/// Something that is asked before it is done.
#[derive(Clone)]
pub struct ToolQuestion {
    pub title: &'static str,
    pub about: String,
    pub button: &'static str,
    pub job: ToolJob,
    pub told: &'static str,
}

/// The answer to a job of [`Workspace::ask_tool`].
pub struct ToolAnswer {
    ticket: u64,
    pub result: Result<ToolDone, Trouble>,
}

/// An answer that a window waits for. A window that is gone drops it: a failure is told to the user
/// in another way then.
pub struct Waiting {
    ticket: u64,
    _open: Rc<()>,
}

impl Waiting {
    pub fn is_for(&self, answer: &ToolAnswer) -> bool {
        self.ticket == answer.ticket
    }
}

/// A job on its way.
struct Asked {
    ticket: u64,
    window: Weak<()>,
    /// Told once it is done.
    told: Option<&'static str>,
    /// Nobody waits for it: the page that needs it shows a failure itself.
    is_quiet: bool,
    job: ToolJob,
}

/// What this frontend keeps of these jobs.
#[derive(Default)]
pub(super) struct ToolDesk {
    last: u64,
    asked: Vec<Asked>,
    /// Shared reminders by conversation.
    pub reminders: HashMap<String, Fetched<Vec<SharedReminder>>>,
    /// Shared reminders taken back since the app started. Their cards say so.
    pub dropped: HashSet<String>,
    pub due: SharedDues,
    pub devices: Fetched<LinkedDevices>,
    /// What the account tells about itself.
    pub own: Fetched<OwnDetails>,
    pub people: People,
}

/// A row of the menu of "+".
pub(super) struct ToolRow {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub glyph: &'static str,
    pub enabled: bool,
    pub ask: ToolAsk,
}

impl EventEmitter<ToolAnswer> for Workspace {}

impl Workspace {
    /// Have the worker do `job`. `told` is said once it is done. `None` when it cannot be done now,
    /// which the user is told.
    pub(super) fn ask_tool(
        &mut self,
        job: ToolJob,
        told: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> Option<Waiting> {
        if !self.can_change_threads(cx) {
            return None;
        }
        let open = Rc::new(());
        let asked = Asked { ticket: 0, window: Rc::downgrade(&open), told, is_quiet: false, job };
        let sent = self.send_tool(asked);
        if sent.is_none() {
            cx.emit(WorkspaceEvent::Failed(NOT_SENT.to_owned()));
        }
        sent.map(|ticket| Waiting { ticket, _open: open })
    }

    /// Read something for a page, which shows itself what comes of it. Returns whether it was asked for.
    fn read_tool(&mut self, job: ToolJob) -> bool {
        if self.stored_only || self.wiping || self.switching {
            return false;
        }
        self.send_tool(Asked { ticket: 0, window: Weak::new(), told: None, is_quiet: true, job }).is_some()
    }

    fn send_tool(&mut self, mut asked: Asked) -> Option<u64> {
        self.desk.last += 1;
        asked.ticket = self.desk.last;
        let command = WorkerCmd::Tool { origin: self.stamp(), ticket: asked.ticket, job: asked.job.clone() };
        if !hand_over(command) {
            return None;
        }
        let ticket = asked.ticket;
        self.desk.asked.push(asked);
        Some(ticket)
    }

    /// The worker did the job with this `ticket`, or could not.
    pub fn tool_done(
        &mut self,
        origin: &AccountStamp,
        ticket: u64,
        result: Result<ToolDone, Trouble>,
        cx: &mut Context<Self>,
    ) {
        if !result_applies(origin, &self.account.uin, account_epoch()) {
            return;
        }
        let Some(place) = self.desk.asked.iter().position(|asked| asked.ticket == ticket) else { return };
        let asked = self.desk.asked.swap_remove(place);
        self.take_tool(&asked.job, &result, cx);
        match &result {
            Ok(_) => asked.told.into_iter().for_each(|told| cx.emit(WorkspaceEvent::Told(told.to_owned()))),
            Err(_) if asked.is_quiet || asked.window.upgrade().is_some() => {}
            Err(trouble) if trouble.is_unsure => cx.emit(WorkspaceEvent::Warned(trouble.text.clone())),
            Err(trouble) => cx.emit(WorkspaceEvent::Failed(trouble.text.clone())),
        }
        cx.emit(ToolAnswer { ticket, result });
        cx.notify();
    }

    /// Keep what the pages show of an answer, and read again what it changed.
    fn take_tool(&mut self, job: &ToolJob, result: &Result<ToolDone, Trouble>, cx: &mut Context<Self>) {
        let failed = || result.as_ref().err().map(|trouble| trouble.text.clone()).unwrap_or_default();
        match (job, result) {
            (ToolJob::EndPoll(id), Ok(_)) => {
                let account = self.stamp();
                if let Some(command) = self.data.poll_action(id.clone(), PollCardAction::Fetch, &account) {
                    super::chat::send(command);
                }
            }
            (ToolJob::RemoveReminder { place, id }, Ok(_)) => {
                self.desk.dropped.insert(id.clone());
                if let Some(known) = self.desk.reminders.get_mut(&place.id).and_then(Fetched::known_mut) {
                    known.retain(|reminder| reminder.id != *id);
                }
            }
            (ToolJob::CreateReminder { place, .. } | ToolJob::ChangeReminder { place, .. }, Ok(_)) => {
                if self.desk.reminders.contains_key(&place.id) {
                    self.read_shared_reminders(&place.id, place.is_group);
                }
            }
            (ToolJob::ListReminders(place), result) => {
                let read = match result {
                    Ok(ToolDone::Reminders(all)) => Ok(all.clone()),
                    _ => Err(failed()),
                };
                self.desk.reminders.entry(place.id.clone()).or_default().answered(read);
            }
            (ToolJob::ListDevices, result) => self.desk.devices.answered(match result {
                Ok(ToolDone::Devices(devices)) => Ok(devices.clone()),
                _ => Err(failed()),
            }),
            (_, Ok(ToolDone::Profile(own))) => self.desk.own.answered(Ok(own.clone())),
            (ToolJob::ReadProfile, Err(trouble)) => self.desk.own.answered(Err(trouble.text.clone())),
            (ToolJob::ListAcquaintances, result) => {
                let read = match result {
                    Ok(ToolDone::Acquaintances(found)) => Ok(found.clone()),
                    _ => Err(failed()),
                };
                self.people_came(read, cx);
            }
            _ => {}
        }
    }

    /// The open conversation, as these jobs name it.
    pub fn open_place(&self) -> Option<Place> {
        self.open_chat().map(|(id, is_group)| Place { id, is_group })
    }

    /// Open a window of this part, if something can be sent now.
    pub fn ask_with_tool(&mut self, ask: ToolAsk, cx: &mut Context<Self>) {
        let works_offline = matches!(ask, ToolAsk::Code(_));
        if works_offline || self.can_change_threads(cx) {
            cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Tool(ask)));
        }
    }

    /// Ask `question` before its job is done.
    pub(super) fn ask_first(&mut self, question: ToolQuestion, cx: &mut Context<Self>) {
        self.ask_with_tool(ToolAsk::Question(Box::new(question)), cx);
    }

    /// Why the user cannot make a poll in the group `id`, as far as is known.
    fn polls_locked(&self, id: &str) -> bool {
        let settings = self.group_desk().get(id).and_then(|group| group.settings.as_ref());
        settings.is_some_and(crate::group_admin::Settings::leaders_make_polls) && self.own_rank(id) == Rank::Member
    }

    /// Learn whether members of the open group make polls.
    pub(super) fn know_open_group(&mut self, cx: &mut Context<Self>) {
        if let Some((id, true)) = self.open_chat() {
            self.know_group(&id, cx);
        }
    }

    /// What can be added to the open conversation.
    pub(super) fn tool_rows(&self) -> Vec<ToolRow> {
        let Some(open) = self.data.selected() else { return Vec::new() };
        let (id, is_group) = (open.id.clone(), open.is_group);
        let is_shared = !crate::chat::is_oa_or_system_thread(open)
            && !crate::chat::is_cloud_thread(open, &self.account.send2me_id);
        let locked = is_group && self.polls_locked(&id);
        let poll = is_group.then_some(ToolRow {
            id: "add-poll",
            name: "Bình chọn",
            about: if locked { POLLS_LOCKED } else { "Hỏi ý kiến cả nhóm" },
            glyph: lucide::LIST_CHECKS,
            enabled: !locked,
            ask: ToolAsk::Poll,
        });
        let row = |id, name, about, glyph, ask| ToolRow { id, name, about, glyph, enabled: true, ask };
        let reminder = if is_group { "Cả nhóm được báo khi đến giờ" } else { "Cả hai được báo khi đến giờ" };
        let card = row("add-card", "Danh thiếp", "Giới thiệu một người trong danh bạ", lucide::USER, ToolAsk::Cards);
        let asks = ToolAsk::Reminder(ReminderForm::default());
        let reminder = is_shared.then(|| row("add-reminder", "Nhắc hẹn chung", reminder, lucide::BELL, asks));
        let account = row(
            "add-account",
            "Số tài khoản",
            "Gửi tài khoản ngân hàng của bạn",
            lucide::CREDIT_CARD,
            ToolAsk::Account,
        );
        poll.into_iter().chain([card]).chain(reminder).chain([account]).collect()
    }

    /// Name of somebody in the open conversation.
    pub(super) fn person_name(&self, id: &str) -> Option<String> {
        let open = self.data.selected()?;
        if let Some(name) = self.chat.members.saved(id) {
            return Some(name.to_owned());
        }
        if !open.is_group {
            return (open.id == id).then(|| open.name.clone());
        }
        let member = info::members(&self.data, open).iter().find(|member| member.id == id)?;
        Some(member.name.clone()).filter(|name| !name.is_empty())
    }

    /// Ask whether the poll `id` ends for good.
    pub(super) fn ask_to_end_poll(&mut self, id: &str, cx: &mut Context<Self>) {
        let about = "Cả nhóm vẫn xem được kết quả, nhưng không ai bình chọn hay đổi lựa chọn được nữa.";
        self.ask_first(
            ToolQuestion {
                title: "Kết thúc bình chọn?",
                about: about.to_owned(),
                button: "Kết thúc",
                job: ToolJob::EndPoll(id.to_owned()),
                told: "Đã kết thúc bình chọn",
            },
            cx,
        );
    }

    /// Ask whether `reminder` of the conversation `place` is taken back.
    pub fn ask_to_drop_shared(&mut self, place: Place, reminder: &SharedReminder, cx: &mut Context<Self>) {
        let whom = if place.is_group { "Cả nhóm" } else { "Cả hai" };
        self.ask_first(
            ToolQuestion {
                title: "Hủy nhắc hẹn?",
                about: format!("{whom} sẽ không được báo “{}” nữa.", reminder.title),
                button: "Hủy nhắc hẹn",
                job: ToolJob::RemoveReminder { place, id: reminder.id.clone() },
                told: "Đã hủy nhắc hẹn",
            },
            cx,
        );
    }

    /// Read the shared reminders of a conversation again.
    pub(super) fn read_shared_reminders(&mut self, id: &str, is_group: bool) {
        let place = Place { id: id.to_owned(), is_group };
        if self.read_tool(ToolJob::ListReminders(place)) {
            self.desk.reminders.entry(id.to_owned()).or_default().start();
        }
    }

    pub(super) fn read_devices(&mut self, cx: &mut Context<Self>) {
        if !self.desk.devices.is_reading() && self.read_tool(ToolJob::ListDevices) {
            self.desk.devices.start();
        }
        cx.notify();
    }

    /// Read what the account tells about itself, once.
    pub(super) fn know_own_details(&mut self) {
        if matches!(self.desk.own, Fetched::Missing) && self.read_tool(ToolJob::ReadProfile) {
            self.desk.own.start();
        }
    }

    /// The number of the account, once it was read.
    pub(super) fn own_phone(&self) -> Option<String> {
        self.desk.own.known().map(|own| own.phone.clone()).filter(|phone| !phone.is_empty())
    }

    pub(super) fn read_people(&mut self, cx: &mut Context<Self>) {
        self.ask_people();
        self.list_contacts(cx);
    }

    pub(super) fn ask_people(&mut self) {
        if !self.desk.people.found.is_reading() && self.read_tool(ToolJob::ListAcquaintances) {
            self.desk.people.found.start();
        }
    }

    /// Reminders of whole conversations are due.
    pub(super) fn shared_due(&mut self, due: Vec<ReminderDue>, is_masked: bool, cx: &mut Context<Self>) {
        for one in due {
            let Some(place) = one.place(&self.account.uin) else { continue };
            let meant = |id: &str| crate::chat::board_grid(id) == place;
            let thread = self.data.threads.iter().find(|thread| thread.is_group == one.is_group && meant(&thread.id));
            let Some(thread) = thread else { continue };
            let is_hidden =
                is_hidden_locked(self.settings.read(cx), &self.unlocked, &thread.id, thread.presentation.hidden);
            let due = SharedDue {
                thread_id: thread.id.clone(),
                place: thread.name.clone(),
                title: one.title,
                start_ms: one.start_ms,
                ahead: one.ahead,
            };
            if self.desk.due.is_news(&due, unix_now() * 1000) {
                self.tell_due(due, is_hidden || is_masked, cx);
            }
        }
    }

    /// Show `due` in the corner of the screen, or as a short notice where such windows are off.
    fn tell_due(&mut self, due: SharedDue, is_secret: bool, cx: &mut Context<Self>) {
        if self.notes.seat.locked {
            let time = self.notes.time(cx);
            return self.desk.due.show(due, time);
        }
        if !self.may_remind(cx) {
            return cx.emit(WorkspaceEvent::Told(due.notice(is_secret)));
        }
        self.chime(cx);
        let time = self.notes.time(cx);
        self.desk.due.show(due, time);
        self.follow_reminder(cx);
    }

    /// Whether the reminder in the corner must not say what it is about.
    pub(super) fn due_is_secret(&self, cx: &gpui::App) -> bool {
        let popup = self.desk.due.popup.as_ref();
        let thread = popup.and_then(|popup| self.thread(&popup.due.thread_id));
        thread.is_none_or(|thread| {
            is_hidden_locked(self.settings.read(cx), &self.unlocked, &thread.id, thread.presentation.hidden)
        })
    }

    pub(super) fn close_due(&mut self, cx: &mut Context<Self>) {
        let time = self.notes.time(cx);
        self.desk.due.close(time);
        self.follow_reminder(cx);
        cx.notify();
    }

    /// "Mở trò chuyện".
    pub fn open_due(&mut self, cx: &mut Context<Self>) {
        let time = self.notes.time(cx);
        if let Some(due) = self.desk.due.close(time) {
            self.open_by_id(&due.thread_id, cx);
            crate::gpui_ui::main_window::come_forward(cx);
        }
        self.follow_reminder(cx);
        cx.notify();
    }

    pub(super) fn snooze_due(&mut self, choice: Snooze, cx: &mut Context<Self>) {
        let time = self.notes.time(cx);
        if let Some(told) = self.desk.due.snooze(choice, chrono::Local::now().naive_local(), time) {
            cx.emit(WorkspaceEvent::Told(told));
        }
        self.follow_reminder(cx);
        cx.notify();
    }

    /// The reminders of conversations that are due.
    pub fn due_reminders(&self) -> &SharedDues {
        &self.desk.due
    }
}
