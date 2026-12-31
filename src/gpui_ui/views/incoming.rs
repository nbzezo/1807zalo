//! What the worker reports about conversations and messages, applied to the main screen.

use std::collections::HashSet;

use gpui::{App, Context, Window};

use super::chat::is_shown;
use super::chat::send;
use super::message_ops::PinAnswer;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_bind::result_applies;
use crate::account_manager::{account_epoch, AccountStamp};
use crate::app_core::attachments::PreparedAttachment;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::arrivals::{
    admit, batch_mut, changes_message_data, publish_known_threads, save_threads, watch_vanishing, Admitted, Turn,
};
use crate::app_core::model::composer::FailedEdit;
use crate::app_core::model::corner_popup::announce_reactions;
use crate::app_core::model::delivery::{Delivery, Reader};
use crate::app_core::model::inbox::ThreadFilter;
use crate::app_core::model::message_actions::shared_with;
use crate::app_core::model::messages::{apply_mute_events, apply_mute_snapshot, EditedMessage, ReactionNotice};
use crate::app_core::model::moved_contacts::{self, Held, Moved};
use crate::app_core::model::own_names;
use crate::app_core::model::phone_sync::{phone_sync_completion_message, PhoneSync};
use crate::app_core::model::sending::{sent_sticker, Unsent};
use crate::app_core::model::threads::save_read_point;
use crate::app_core::settings::{format_simple_tray_notification, AppSettings, TrayBubbleMode};
use crate::app_core::worker::WorkerCmd;
use crate::app_lock::mask_notification_content;
use crate::chat::{
    apply_pinned_threads, apply_server_group_names, is_clear_reaction, matches_account_activation,
    sanitize_pinned_thread_ids, FriendshipStatus, SplitPriorityUpdateEffect, Thread,
};
use crate::gpui_ui::main_window;
use crate::history_sync::PhoneSyncReport;
use crate::outgoing::{self, sent_message};
use crate::outgoing_mentions;
use crate::pin_pending::PinState;
use crate::reactions::{save_banner_mark_later, ReactionEvent};

/// Pause before messages that could not be written are written again.
const SAVE_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

/// How the window is while something arrives.
#[derive(Clone, Copy)]
pub struct Seat {
    /// The user has the window in front of them, unlocked.
    pub focused: bool,
    /// Notices name neither the sender nor the text.
    pub masked: bool,
}

/// A sound and a notice outside the window.
#[derive(Clone)]
pub struct Alert {
    pub sound: bool,
    /// Flash the taskbar button on Windows while the user is elsewhere.
    pub flash: bool,
    /// Title and text of each notice of the system.
    pub banners: Vec<(String, String)>,
    /// What the tray icon says instead on Windows; `None` when the user turned that off.
    pub tray: Option<String>,
}

impl Alert {
    /// The notice of `banners` about another account, as the settings allow. `unread` counts every
    /// account.
    pub fn of_other_account(
        settings: &AppSettings,
        banners: Vec<(String, String)>,
        unread: usize,
        masked: bool,
    ) -> Option<Self> {
        settings.enable_notifications.then(|| Self {
            sound: settings.play_notification_sound,
            flash: false,
            banners: match settings.tray_bubble_mode {
                TrayBubbleMode::Off => Vec::new(),
                TrayBubbleMode::Simple => vec![("1807zalo".to_owned(), format_simple_tray_notification(unread))],
                TrayBubbleMode::Full => banners,
            },
            tray: tray_text(settings, masked, "Bạn có tin nhắn mới", unread),
        })
    }
}

/// What the tray icon says about `text`, as the settings allow.
fn tray_text(settings: &AppSettings, masked: bool, text: &str, count: usize) -> Option<String> {
    match settings.tray_bubble_mode {
        TrayBubbleMode::Off => None,
        TrayBubbleMode::Simple => Some(format_simple_tray_notification(count)),
        TrayBubbleMode::Full => Some(if masked { "Bạn có thông báo mới" } else { text }.to_owned()),
    }
}

/// The conversations that changed, to be written.
pub(super) enum Changed {
    Nothing,
    One(String),
    These(HashSet<String>),
    All,
}

impl Changed {
    pub(super) fn one(id: String, changed: bool) -> Self {
        if changed {
            Self::One(id)
        } else {
            Self::Nothing
        }
    }
}

impl Workspace {
    /// Apply an event about conversations or messages; any other is ignored, and so is one that is
    /// not for the account on screen.
    pub fn receive(&mut self, event: GuiEvent, seat: Seat, window: &mut Window, cx: &mut Context<Self>) {
        if !self.loaded {
            return self.early.push((event, seat));
        }
        let Some(event) = self.sync_event(event, cx) else { return };
        let Some(event) = self.history_came(event, cx) else { return };
        let Some(event) = self.note_event(event, cx).and_then(|event| self.reminder_event(event, cx)) else { return };
        let delivery = Delivery::of(&event);
        let turn = Turn::new(&self.account.uin, account_epoch(), self.switching);
        let mut event = match admit(event, &turn) {
            Admitted::Take(event) => event,
            Admitted::Hold(event) => return self.data.switch_held.push(event),
            Admitted::Drop => return,
        };
        if changes_message_data(&event) {
            self.library.data.outdated();
        }
        if let Some(batch) = batch_mut(&mut event) {
            self.delete_marks.load(&self.account.uin, account_epoch());
            self.delete_marks.drop_deleted(batch, &self.data.threads);
            self.removals.hold(batch);
        }
        let Some(changed) = self.apply(event, delivery, seat, cx) else { return };
        self.save(changed);
        self.show_unread(window, cx);
        self.refresh(cx);
    }

    /// Another account is being opened: hold back conversations that come until that worked or failed.
    pub fn begin_switch(&mut self, cx: &mut Context<Self>) {
        self.flush_group_notes(cx);
        self.take_sticky_words(cx);
        self.switching = true;
        self.follow_stickies(cx);
        self.interrupt_history("Đã dừng tìm tệp khi chuyển tài khoản. Hãy thử lại nếu còn ở tài khoản này.", cx);
        self.stop_note_media();
        self.clear_feed(cx);
    }

    /// The other account could not be opened: take what came meanwhile.
    pub fn end_switch(&mut self, seat: Seat, window: &mut Window, cx: &mut Context<Self>) {
        self.switching = false;
        self.follow_stickies(cx);
        let (held, dropped) = self.data.switch_held.take();
        if dropped > 0 {
            crate::logger::log_error("gpui::account_switch", &format!("{dropped} held batches dropped for space"));
        }
        for event in held {
            self.receive(event, seat, window, cx);
        }
    }

    /// Returns what has to be written, or `None` when the event is of no concern here.
    fn apply(&mut self, event: GuiEvent, delivery: Delivery, seat: Seat, cx: &mut Context<Self>) -> Option<Changed> {
        let (uin, epoch) = (self.account.uin.clone(), account_epoch());
        let ours = |origin: &AccountStamp| result_applies(origin, &uin, epoch);
        let same_turn = |of: &str, turn: u64| matches_account_activation(of, turn, &uin, epoch);
        Some(match event {
            GuiEvent::ThreadsUpdated { threads, .. }
            | GuiEvent::LiveThreadsUpdated { threads, .. }
            | GuiEvent::HistoryThreadsLoaded { threads, .. } => self.merge(threads, delivery, seat, cx),
            GuiEvent::ReactionEventsReceived(events) => self.reacted(&events, seat, cx),
            GuiEvent::Reacted { origin, thread_id, msg_id, ts, reaction }
                if ours(&origin) && is_clear_reaction(&reaction) =>
            {
                let changed = self.data.clear_reaction(&uin, &thread_id, &msg_id, ts);
                Changed::one(thread_id, changed)
            }
            GuiEvent::MessageDeleted { origin, thread_id, msg_id, ts } if ours(&origin) => {
                self.delete_marks.load(&uin, epoch);
                self.delete_marks.add_keys(&self.data.deleted_keys(&thread_id, &msg_id));
                let changed = self.data.delete_message(&thread_id, &msg_id, ts);
                Changed::one(thread_id, changed)
            }
            GuiEvent::MessageRecalled { origin, thread_id, msg_id, ts } if ours(&origin) => {
                let recalled = self.data.recall_message(&thread_id, &msg_id, ts);
                if recalled == Some(true) {
                    cx.emit(WorkspaceEvent::Told("Đã thu hồi tin nhắn với mọi người".to_owned()));
                }
                Changed::one(thread_id, recalled.is_some())
            }
            GuiEvent::MessageEdited {
                origin,
                thread_id,
                old_msg_id,
                old_text,
                new_text,
                new_msg_id,
                new_ts,
                mentions,
            } if ours(&origin) => {
                let edited = EditedMessage { id: new_msg_id.clone(), ts: new_ts, text: new_text, mentions: &mentions };
                let changed = self.data.edit_message(&self.data.id_now(&thread_id), &old_msg_id, edited);
                let (db, thread) = (crate::store::db_path_for_account(&uin), thread_id.clone());
                crate::store_jobs::shared().submit(db, "gpui::save_message_edit", move |store| {
                    store.replace_edited_message(&old_msg_id, &new_msg_id, &thread, &old_text, new_ts)?;
                    Ok(())
                });
                Changed::one(thread_id, changed)
            }
            GuiEvent::MessageSent { origin, client_message_id, thread_id, text, msg_id, mentions } if ours(&origin) => {
                self.held_draft_sent(&thread_id, &text);
                let mut sent = sent_message(&client_message_id, &msg_id, text, None);
                outgoing_mentions::record(&mut sent, &mentions);
                self.sent(&thread_id, sent)
            }
            GuiEvent::QuoteSent { origin, client_message_id, thread_id, text, msg_id, quoted } if ours(&origin) => {
                self.sent(&thread_id, sent_message(&client_message_id, &msg_id, text, Some(&quoted)))
            }
            GuiEvent::StickerSent {
                origin,
                client_message_id,
                thread_id,
                msg_id,
                sticker_id,
                cate_id,
                sticker_type,
            } if ours(&origin) => {
                let sent = sent_sticker(client_message_id, msg_id, (sticker_id, cate_id, sticker_type));
                self.announce_sent(&thread_id, &sent, cx);
                self.sent(&thread_id, sent)
            }
            GuiEvent::AttachmentSent { origin, thread_id, msg } if ours(&origin) => {
                self.announce_sent(&thread_id, &msg, cx);
                self.sent(&thread_id, msg)
            }
            GuiEvent::SendFailed { origin, client_message_id: client_id, delivery, thread_id, text, error }
                if ours(&origin) =>
            {
                self.send_failed(Unsent { origin, client_id, thread_id, text }, delivery, &error, cx);
                Changed::Nothing
            }
            GuiEvent::EditFailed { origin, thread_id, old_msg_id, new_text, mentions, stage, reason }
                if ours(&origin) =>
            {
                let failed = FailedEdit {
                    thread_id: &self.data.id_now(&thread_id),
                    old_id: &old_msg_id,
                    text: &new_text,
                    mentions: &mentions,
                    stage,
                };
                self.edit_failed(failed, &reason, cx);
                Changed::Nothing
            }
            GuiEvent::ScreenshotCaptured { origin, to_id, path, width, height, image } if ours(&origin) => {
                self.add_files(&to_id, vec![PreparedAttachment { path, preview: Some((width, height, image)) }], 0, cx);
                Changed::Nothing
            }
            GuiEvent::AttachmentsPrepared { origin, to_id, batch } if ours(&origin) => {
                self.add_files(&to_id, batch.items, batch.truncated, cx);
                Changed::Nothing
            }
            GuiEvent::RefreshFinished { origin, threads, messages, errors, manual } if ours(&origin) => {
                if messages > 0 {
                    self.data.hydrated_threads.clear();
                    if self.data.selected().is_some_and(|open| !self.data.history_reached_start.contains(&open.id)) {
                        self.ask_history(false);
                    }
                }
                if manual {
                    cx.emit(match errors.first() {
                        None => {
                            WorkspaceEvent::Told(format!("✅ Đã làm mới {threads} hội thoại ({messages} tin nhắn)"))
                        }
                        Some(first) => WorkspaceEvent::Warned(format!(
                            "⚠️ Làm mới {threads} hội thoại · {} lỗi (vd. {first})",
                            errors.len()
                        )),
                    });
                }
                Changed::Nothing
            }
            GuiEvent::PhoneSyncFinished {
                uin: of,
                mut threads,
                protocol,
                added,
                phone_added,
                cloud_added,
                active_threads,
                conversations_discovered,
                cancelled,
                failure_reason,
                error,
                phone_error,
                warnings,
            } if of.is_empty() || of == uin => {
                if added > 0 || phone_added > 0 || cloud_added > 0 || !threads.is_empty() {
                    self.data.forget_history();
                }
                self.delete_marks.load(&uin, epoch);
                self.delete_marks.drop_deleted(&mut threads, &self.data.threads);
                self.removals.hold(&mut threads);
                let changed = if threads.is_empty() { Changed::Nothing } else { Changed::All };
                self.data.merge_synced(threads, &self.settings.read(cx).pinned_threads);
                self.show_own_names(cx);
                let report = PhoneSyncReport {
                    protocol,
                    added,
                    phone_added,
                    cloud_added,
                    active_threads,
                    conversations_discovered,
                    failure_reason,
                    error,
                    warnings,
                };
                let told = phone_sync_completion_message(&report, cancelled, phone_error.as_deref());
                self.sync.phone = PhoneSync { progress: 0.0, status: told.clone(), report: Some(report) };
                cx.emit(WorkspaceEvent::Told(told));
                changed
            }
            GuiEvent::ForwardFinished { origin, target_name, error } if ours(&origin) => {
                let (told, shared) = shared_with(&target_name, error.as_deref());
                cx.emit(if shared { WorkspaceEvent::Told(told) } else { WorkspaceEvent::Failed(told) });
                Changed::Nothing
            }
            GuiEvent::MessageActionTold { origin, text, failed } if ours(&origin) => {
                cx.emit(if failed { WorkspaceEvent::Warned(text) } else { WorkspaceEvent::Told(text) });
                Changed::Nothing
            }
            GuiEvent::MessagePinResult { origin, thread_id, msg_id, pin, topic_id, error, seq } if ours(&origin) => {
                let topic_id = if pin { topic_id } else { String::new() };
                let result = error.map_or(Ok(PinState { pinned: pin, topic_id }), Err);
                self.pin_answered(PinAnswer { thread_id, msg_id, seq, result }, cx)
            }
            GuiEvent::MessagesRehomed { origin, moved } if ours(&origin) => {
                let changed = self.data.take_rehomed(moved);
                self.read_reminders(cx);
                self.read_saved(cx);
                Changed::These(changed)
            }
            GuiEvent::PersistFailed { origin, tell } if ours(&origin) => {
                self.ledger.reset();
                self.save_again = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(SAVE_AGAIN_AFTER).await;
                    let _ = view.update(cx, |view, _| view.save(Changed::All));
                }));
                if let Some(text) = tell {
                    cx.emit(WorkspaceEvent::Failed(text.to_owned()));
                }
                Changed::Nothing
            }
            GuiEvent::CallNotice { origin, thread_id, text, msg_id } if ours(&origin) => {
                self.recordings.update(cx, |recordings, cx| recordings.look(cx));
                match outgoing::thread_of(&mut self.data.threads, &thread_id, "") {
                    Some(thread) => {
                        let sent = sent_message("", &msg_id, text, None);
                        (thread.preview, thread.time) = (sent.text.clone(), sent.time.clone());
                        let id = thread.id.clone();
                        outgoing::confirm(thread, sent);
                        Changed::One(id)
                    }
                    None => Changed::Nothing,
                }
            }
            GuiEvent::VanishExpired { thread_id, expired_ids } => {
                let changed = self.data.expire_messages(&thread_id, &expired_ids);
                Changed::one(thread_id, changed)
            }
            GuiEvent::VanishSettingChanged { origin, thread_id, duration_sec, started_at_sec } if ours(&origin) => {
                self.data.set_vanish(&thread_id, duration_sec, started_at_sec);
                watch_vanishing(&Turn::new(&uin, epoch, self.switching), &self.data.threads);
                Changed::Nothing
            }
            GuiEvent::ScheduledListUpdated { origin } if ours(&origin) => {
                self.read_scheduled(true, cx);
                Changed::Nothing
            }
            GuiEvent::ReminderDue { origin, items } if ours(&origin) => {
                self.reminders_due(origin, items, seat, cx);
                Changed::Nothing
            }
            GuiEvent::ReminderListUpdated => {
                self.read_reminders(cx);
                Changed::Nothing
            }
            GuiEvent::ScriptToast { message, .. } => {
                let told = if seat.masked { "🔔 Bạn có thông báo mới".to_owned() } else { message };
                cx.emit(WorkspaceEvent::Told(told));
                Changed::Nothing
            }
            GuiEvent::ScriptLogsUpdated { thread_id } => {
                self.script_logged(&thread_id, cx);
                Changed::Nothing
            }
            GuiEvent::TypingEventsReceived { origin, events } if ours(&origin) => {
                self.data.take_typing(events, &uin, cx.background_executor().now());
                self.typing_ends = Some(cx.spawn(async move |view, cx| loop {
                    let now = cx.background_executor().now();
                    let Ok(Some(end)) = view.update(cx, |view, _| view.data.typing.next_end(now)) else { return };
                    cx.background_executor().timer(end - now).await;
                    let _ = view.update(cx, |view, cx| view.refresh(cx));
                }));
                Changed::Nothing
            }
            GuiEvent::SeenEventsReceived { origin, events } if ours(&origin) => {
                self.data.take_seen(&events);
                Changed::Nothing
            }
            GuiEvent::SeenNotSent { origin, thread_id } if ours(&origin) => {
                let id = self.data.id_now(&thread_id);
                self.data.seen_failed.insert(id);
                Changed::Nothing
            }
            GuiEvent::ReadElsewhere { origin, points } if ours(&origin) => {
                let moved = self.data.read_elsewhere(&points);
                for (thread_id, message_id, is_read) in moved {
                    if is_read {
                        self.corner.update(cx, |corner, cx| corner.was_read(&thread_id, cx));
                    }
                    save_read_point(&uin, &thread_id, message_id);
                }
                Changed::Nothing
            }
            GuiEvent::GroupMembersLoaded { group_id, members } => {
                self.data.set_members(group_id, members);
                Changed::Nothing
            }
            GuiEvent::GroupMembersChanged { origin, group_ids } if ours(&origin) => {
                for id in &group_ids {
                    self.ask_members_again(id);
                    self.group_moved(id, cx);
                }
                Changed::Nothing
            }
            GuiEvent::FriendshipChanged { origin, user_id, status, notice } if ours(&origin) => {
                self.friendship_changed(user_id, status, notice, seat, cx);
                Changed::Nothing
            }
            GuiEvent::FriendsLoaded { ids, .. } if !ids.is_empty() => {
                self.data.set_friends(&ids, &self.account.send2me_id);
                self.friend_ids = ids;
                Changed::Nothing
            }
            GuiEvent::FriendStatusChecked { origin, user_id, status, online, is_oa } if ours(&origin) => {
                if status == FriendshipStatus::Friend && !is_oa {
                    self.count_friend(&user_id, true);
                }
                self.people_changed(&user_id, status, cx);
                self.data.set_friend_status(user_id, status, online, is_oa);
                Changed::Nothing
            }
            GuiEvent::FriendStepFailed { origin, user_id } if ours(&origin) => {
                self.desk.people.failed(&user_id);
                cx.notify();
                Changed::Nothing
            }
            GuiEvent::SharedRemindersDue { origin, due } if ours(&origin) => {
                self.shared_due(due, seat.masked, cx);
                Changed::Nothing
            }
            GuiEvent::LinkPreviewReady { origin, meta } if ours(&origin) => {
                self.link_came(&meta);
                Changed::These(self.data.take_link_preview(&meta, |thumb| is_shown(thumb, cx)))
            }
            GuiEvent::MuteSnapshotSynced { mute_map, .. } => {
                self.change_settings(cx, |settings, threads| apply_mute_snapshot(settings, threads, mute_map));
                Changed::All
            }
            GuiEvent::MuteEventsReceived { events, .. } if !events.is_empty() => {
                self.change_settings(cx, |settings, threads| apply_mute_events(settings, threads, events));
                Changed::All
            }
            GuiEvent::PhoneBook { origin, event } if ours(&origin) => {
                self.phone_book_came(event, cx);
                Changed::Nothing
            }
            GuiEvent::GroupNamesSynced { names, .. } => {
                self.groups_renamed(names, cx);
                Changed::Nothing
            }
            GuiEvent::UnreadMarksSynced { marks, .. } => {
                self.data.take_unread_marks(&marks);
                Changed::Nothing
            }
            GuiEvent::PinnedSnapshotSynced { pinned_ids, .. } => {
                self.change_settings(cx, |settings, threads| {
                    settings.pinned_threads = sanitize_pinned_thread_ids(&pinned_ids);
                    apply_pinned_threads(threads, &settings.pinned_threads);
                });
                Changed::All
            }
            GuiEvent::ArchivedChatStatusSynced { uin: of, activation_gen, enabled }
                if same_turn(&of, activation_gen) =>
            {
                let effect = self.split_priority.on_synced(enabled);
                self.split_inbox(effect, cx);
                Changed::Nothing
            }
            GuiEvent::ArchivedChatStatusUpdated { uin: of, activation_gen, enabled, previous, op_seq, error }
                if same_turn(&of, activation_gen) =>
            {
                let effect = self.split_priority.on_update_result(op_seq, enabled, previous, error.is_none());
                self.split_inbox(effect, cx);
                if let Some(why) = error {
                    cx.emit(WorkspaceEvent::Failed(format!("Không thể đồng bộ mục Ưu tiên/Khác: {why}")));
                }
                Changed::Nothing
            }
            GuiEvent::ArchivedChatListSynced { uin: of, activation_gen, items, version }
                if same_turn(&of, activation_gen) =>
            {
                self.drive.files.tabs_known(true);
                self.archived.apply_synced_list(items, version);
                Changed::Nothing
            }
            GuiEvent::ArchivedThreadUpdated {
                uin: of,
                activation_gen,
                thread_id,
                is_group,
                archived,
                previous_archived,
                op_seq,
                version,
                synced_snapshot,
                error,
            } if same_turn(&of, activation_gen) => {
                self.archived.apply_thread_updated(
                    &thread_id,
                    is_group,
                    archived,
                    previous_archived,
                    op_seq,
                    version,
                    synced_snapshot,
                    error.is_none(),
                );
                if let Some(why) = error {
                    cx.emit(WorkspaceEvent::Failed(format!("Không thể chuyển mục hội thoại: {why}")));
                }
                Changed::Nothing
            }
            event => return self.thread_answered(event, cx),
        })
    }

    /// Merge a batch of conversations and their messages into the list.
    fn merge(&mut self, threads: Vec<Thread>, how: Delivery, seat: Seat, cx: &mut Context<Self>) -> Changed {
        if threads.is_empty() {
            return Changed::Nothing;
        }
        if how.live {
            self.data.end_typing(&threads);
            let now = cx.background_executor().now();
            for update in &threads {
                self.chat.announce(self.data.selected(), update, now);
            }
        }
        self.data.incoming_popup = self.corner.update(cx, |corner, _| corner.take());
        let mut parked = main_window::take_parked(cx);
        let reader = Reader {
            uin: &self.account.uin,
            settings: self.settings.read(cx),
            unlocked_hidden: &self.unlocked,
            reading: seat.focused && self.shows_messages(cx),
            parked: parked.is_some(),
            masked: seat.masked,
        };
        let mut record = |thread: &Thread, seen: &str| {
            parked.as_mut().is_some_and(|parked| parked.record(reader.uin, &thread.id, &thread.messages, seen))
        };
        let merged = self.data.merge_batch(threads, how, &reader, &mut self.chat.shown, &mut record);
        main_window::put_parked(parked, cx);
        let popup = self.data.incoming_popup.take();
        self.corner.update(cx, |corner, cx| corner.show(popup, cx));
        self.follow_moved(&merged.moved, cx);
        if !merged.zalo_names.is_empty() {
            let uin = self.account.uin.clone();
            self.change_settings(cx, |settings, _| own_names::learn(settings, &uin, merged.zalo_names));
        }
        if !merged.late_recalls.is_empty() {
            let (db, recalls) = (crate::store::db_path_for_account(&self.account.uin), merged.late_recalls);
            crate::store_jobs::shared().submit(db, "gpui::late_recall", move |store| {
                for recall in &recalls {
                    store.recall_stored(recall)?;
                }
                Ok(())
            });
        }
        if let Some((thread_id, message_id)) = merged.read_point {
            save_read_point(&self.account.uin, &thread_id, message_id);
        }
        watch_vanishing(&Turn::new(&self.account.uin, account_epoch(), self.switching), &self.data.threads);
        if seat.masked && !merged.watch_toasts.is_empty() {
            cx.emit(WorkspaceEvent::Told("🔔 Bạn có thông báo mới".to_owned()));
        } else {
            for toast in merged.watch_toasts {
                cx.emit(WorkspaceEvent::Told(toast));
            }
        }
        self.run_message_scripts(merged.script_messages, cx);
        let settings = self.settings.read(cx);
        if merged.alert && settings.enable_notifications {
            let unread = self.data.unread_counts.values().sum();
            cx.emit(WorkspaceEvent::Alert(Alert {
                sound: settings.play_notification_sound,
                flash: true,
                banners: merged.banners,
                tray: tray_text(settings, seat.masked, "Bạn có tin nhắn mới", unread),
            }));
        }
        if how.history {
            Changed::Nothing
        } else if merged.rewrite_all {
            Changed::All
        } else {
            Changed::These(merged.touched)
        }
    }

    /// Keep the list of friends in step. An empty one was not read yet and stays so, because it
    /// would leave out everybody else.
    fn count_friend(&mut self, user_id: &str, is_friend: bool) {
        if !is_friend {
            self.friend_ids.remove(user_id);
        } else if !self.friend_ids.is_empty() {
            self.friend_ids.insert(user_id.to_owned());
        }
    }

    /// The server told how somebody stands to the user now. The same comes over two ways, so the
    /// user is told once.
    fn friendship_changed(
        &mut self,
        user_id: String,
        status: FriendshipStatus,
        notice: Option<String>,
        seat: Seat,
        cx: &mut Context<Self>,
    ) {
        let is_friend = status == FriendshipStatus::Friend;
        self.count_friend(&user_id, is_friend);
        self.data.mark_friend(&user_id, is_friend);
        self.data.checking_friend_status.remove(&user_id);
        self.people_changed(&user_id, status, cx);
        let is_withheld = seat.masked || self.withholds_person(&user_id, cx);
        let is_known = self.data.friend_status_map.insert(user_id, status) == Some(status);
        let Some(notice) = notice.filter(|_| !is_known) else { return };
        let told = if is_withheld { "🔔 Bạn có thông báo mới".to_owned() } else { notice };
        let settings = self.settings.read(cx);
        if settings.enable_notifications {
            let unread = self.data.unread_counts.values().sum();
            cx.emit(WorkspaceEvent::Alert(Alert {
                sound: settings.play_notification_sound,
                flash: true,
                banners: vec![("Kết bạn".to_owned(), told.clone())],
                tray: tray_text(settings, is_withheld, &told, unread),
            }));
        }
        cx.emit(WorkspaceEvent::Told(told));
    }

    fn reacted(&mut self, events: &[ReactionEvent], seat: Seat, cx: &mut Context<Self>) -> Changed {
        let reading = seat.focused && self.shows_messages(cx);
        let reacted = self.data.take_reactions(events, &self.account.uin, self.settings.read(cx), reading);
        if let Some(mark) = reacted.mark {
            save_banner_mark_later(&self.account.uin, mark);
        }
        let time = self.chat.time(cx.background_executor().now());
        for (key, emoji) in &reacted.fresh {
            self.chat.pops.start(key, emoji, time);
        }
        let count = reacted.notices.len();
        if count > 0 {
            let unlocked = &self.unlocked;
            let is_masked =
                |notice: &ReactionNotice| seat.masked || (notice.hidden && !unlocked.contains(&notice.thread_id));
            let tell = |popup: &mut _, settings: &_| announce_reactions(popup, &reacted.notices, settings, is_masked);
            self.corner.update(cx, |corner, cx| corner.tell(tell, cx));
            let settings = self.settings.read(cx);
            let unread = self.data.unread_counts.values().sum();
            let simple = || vec![("1807zalo".to_owned(), format_simple_tray_notification(count))];
            let banners = match settings.tray_bubble_mode {
                TrayBubbleMode::Off => Vec::new(),
                TrayBubbleMode::Simple => simple(),
                TrayBubbleMode::Full if seat.masked => vec![mask_notification_content(true, true, "", "", count)],
                TrayBubbleMode::Full => {
                    let shown = |notice: ReactionNotice| {
                        let locked = notice.hidden && !self.unlocked.contains(&notice.thread_id);
                        mask_notification_content(locked, locked, &notice.title, &notice.body, 1)
                    };
                    reacted.notices.into_iter().map(shown).collect()
                }
            };
            cx.emit(WorkspaceEvent::Alert(Alert {
                sound: settings.play_notification_sound,
                flash: false,
                banners,
                tray: tray_text(settings, seat.masked, "Bạn có lượt bày tỏ cảm xúc mới", unread),
            }));
        }
        Changed::These(reacted.changed)
    }

    /// People are listed under other ids now: what the user made for them goes along.
    fn follow_moved(&mut self, moved: &[Moved], cx: &mut Context<Self>) {
        if moved.is_empty() {
            return;
        }
        self.take_marked(cx);
        let settings = self.settings.clone();
        settings.update(cx, |settings, cx| {
            for one in moved {
                let held = Held {
                    data: &self.data,
                    settings,
                    unlocked: &mut self.unlocked,
                    composer: &mut self.compose.model,
                    drafts: &mut self.compose.drafts,
                    changes: &mut self.compose.changes,
                    labels: self.labels.as_mut().map(|labels| &mut labels.threads),
                    planned: &mut self.planned.model,
                    saved: &mut self.saved,
                    scripts: &mut self.script_work.model,
                    info: &mut self.info.model,
                };
                moved_contacts::follow(one, &self.account.uin, held);
            }
            settings.save();
            cx.notify();
        });
        moved_contacts::store(&self.account.uin, moved);
        self.read_planned(cx);
        self.read_saved(cx);
        cx.notify();
    }

    /// Show the names the server has for groups now, and store them. Names the user gave stay, with
    /// the new one to go back to.
    pub(super) fn groups_renamed(&mut self, names: Vec<(String, String)>, cx: &mut Context<Self>) {
        let uin = self.account.uin.clone();
        let learned = own_names::new_group_names(self.settings.read(cx), &uin, &self.data.threads, &names);
        if !learned.is_empty() {
            self.change_settings(cx, |settings, _| own_names::learn(settings, &uin, learned));
        }
        if apply_server_group_names(&mut self.data.threads, &names) && !self.stored_only {
            publish_known_threads(&Turn::new(&uin, account_epoch(), self.switching), &self.data.threads);
        }
        if !self.wiping {
            let db = crate::store::db_path_for_account(&uin);
            crate::store_jobs::shared()
                .submit(db, "gpui::group_names", move |store| store.sync_group_names(&names).map(|_| ()));
        }
    }

    /// Put the names the user gave on conversations that were just listed.
    pub(super) fn show_own_names(&mut self, cx: &App) {
        own_names::show(self.settings.read(cx), &self.account.uin, &mut self.data.threads);
    }

    /// Take over settings from the server or another device.
    pub(super) fn change_settings<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut AppSettings, &mut Vec<Thread>) -> R,
    ) -> R {
        let threads = &mut self.data.threads;
        self.settings.update(cx, |settings, cx| {
            let done = change(settings, threads);
            settings.save();
            cx.notify();
            done
        })
    }

    /// Split the list into "Ưu tiên" and "Khác", or no longer, here and on the server.
    pub fn ask_to_split(&mut self, split: bool, cx: &mut Context<Self>) {
        let before = self.settings.read(cx).split_priority_inbox;
        if !split && self.filter == ThreadFilter::Other {
            self.filter = ThreadFilter::All;
        }
        self.split_inbox(SplitPriorityUpdateEffect::Apply(split), cx);
        if self.stored_only {
            return;
        }
        let (previous, op_seq) = self.split_priority.begin_toggle(before);
        send(WorkerCmd::SetSplitPriorityInbox {
            uin: self.account.uin.clone(),
            activation_gen: account_epoch(),
            enabled: split,
            previous,
            op_seq,
        });
    }

    fn split_inbox(&mut self, effect: SplitPriorityUpdateEffect, cx: &mut Context<Self>) {
        let SplitPriorityUpdateEffect::Apply(split) = effect else { return };
        let uin = self.account.uin.clone();
        let settings = self.settings.read(cx);
        if settings.split_priority_inbox != split || settings.split_priority_inbox_by_uin.get(&uin) != Some(&split) {
            self.change_settings(cx, |settings, _| {
                settings.split_priority_inbox = split;
                settings.split_priority_inbox_by_uin.insert(uin, split);
            });
        }
    }

    /// Queue what changed to be written.
    pub(super) fn save(&mut self, changed: Changed) {
        let changed = match changed {
            Changed::Nothing => return,
            _ if self.wiping => {
                self.unsaved = true;
                return;
            }
            Changed::One(id) => Some(HashSet::from([id])),
            Changed::These(ids) => Some(ids),
            Changed::All => None,
        };
        let turn = Turn::new(&self.account.uin, account_epoch(), self.switching);
        save_threads(&mut self.ledger, &turn, &mut self.data.threads, changed.as_ref());
    }
}
