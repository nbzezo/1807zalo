//! Messages on their way out: shown at once as "being sent", then confirmed or marked as failed.

use crate::account_manager::AccountStamp;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::threads::ThreadDataState;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::chat::{ChatMessage, Thread};
use crate::contact_card::SharedPerson;
use crate::message_model::DeliveryState;
use crate::outbox::RecoveryBook;
use crate::outgoing::{self, FailureOutcome};
use crate::outgoing_mentions::{of_message, wire_mentions, OutgoingMention};

/// A text message to send, or the card of somebody.
pub struct Outgoing {
    pub client_id: u64,
    pub thread_id: String,
    pub is_group: bool,
    pub text: String,
    pub quoted: Option<ChatMessage>,
    pub mentions: Vec<OutgoingMention>,
    /// Whose card is sent in the place of a text.
    pub person: Option<SharedPerson>,
}

impl Outgoing {
    pub fn new(
        thread_id: &str,
        is_group: bool,
        text: String,
        quoted: Option<ChatMessage>,
        mentions: Vec<OutgoingMention>,
    ) -> Self {
        let client_id = crate::chat::next_client_message_id();
        Self { client_id, thread_id: thread_id.to_owned(), is_group, text, quoted, mentions, person: None }
    }

    /// The card of `person`.
    pub fn card(thread_id: &str, is_group: bool, person: SharedPerson) -> Self {
        let card = Self::new(thread_id, is_group, String::new(), None, Vec::new());
        Self { person: Some(person), ..card }
    }

    /// The message to show until the server answers.
    pub fn echo(&self) -> ChatMessage {
        let key = self.client_id.to_string();
        let mut echo = outgoing::sent_message(&key, "", self.text.clone(), self.quoted.as_ref());
        let tagged = wire_mentions(&self.text, &self.mentions);
        if self.is_group && !tagged.is_empty() {
            echo.wire_ref.fields.insert("mentions".into(), serde_json::Value::Array(tagged));
        }
        if let Some(person) = &self.person {
            person.show_in(&mut echo);
        }
        echo
    }

    pub fn command(self, origin: AccountStamp) -> WorkerCmd {
        let Self { client_id, thread_id: to_id, is_group, text, quoted, mentions, person } = self;
        if let Some(person) = person {
            return WorkerCmd::SendContact { origin, client_id, to_id, is_group, person };
        }
        match quoted {
            Some(quoted) => WorkerCmd::SendQuote { origin, client_id, to_id, text, quoted, is_group, mentions },
            None => WorkerCmd::SendMessage { origin, client_id: Some(client_id), to_id, text, is_group, mentions },
        }
    }
}

/// Where a failed send is now.
pub struct SendFailure {
    pub outcome: FailureOutcome,
    /// The conversation can have another ID than when the message was sent.
    pub thread_id: String,
    /// The user does not see the failed mark: another conversation is open.
    pub elsewhere: bool,
}

impl ThreadDataState {
    /// Show `echo` and hand the message to the worker.
    pub fn send_text(&mut self, message: Outgoing, echo: ChatMessage, origin: AccountStamp) {
        let (key, thread_id) = (message.client_id.to_string(), message.thread_id.clone());
        if let Some(thread) = self.thread_mut(&thread_id) {
            outgoing::insert_echo(thread, echo);
        }
        let command = message.command(origin);
        if !WORKER_TX.get().is_some_and(|worker| worker.send(command).is_ok()) {
            if let Some(thread) = self.thread_mut(&thread_id) {
                outgoing::mark_unsent(thread, &key, DeliveryState::Failed);
            }
        }
    }

    /// Take a failed message out of a conversation to send it again at its end. Returns it with the
    /// client ID it had, whose outbox row is done with, or why it cannot be sent now.
    pub fn take_for_resend(
        &mut self,
        thread_id: &str,
        message_id: &str,
    ) -> Result<Option<(Outgoing, String)>, &'static str> {
        let Some(thread) = self.thread_mut(thread_id) else { return Ok(None) };
        let find = |id: &str| thread.messages.iter().find(|message| message.id == id);
        let reply = find(message_id).and_then(|message| message.reply_to_id.clone());
        let quoted = reply.as_deref().and_then(find).cloned();
        if reply.is_some() && quoted.is_none() {
            return Err("Chưa tải tin gốc để trả lời. Cuộn lên tải thêm tin cũ rồi gửi lại.");
        }
        let is_group = thread.is_group;
        let Some(unsent) = outgoing::take_unsent(thread, message_id) else { return Ok(None) };
        let message = match SharedPerson::on(&unsent) {
            Some(person) => Outgoing::card(thread_id, is_group, person),
            None => {
                let mentions = of_message(&unsent);
                Outgoing::new(thread_id, is_group, unsent.text, quoted, mentions)
            }
        };
        Ok(Some((message, unsent.client_message_id)))
    }

    /// Drop a failed message. Returns the client ID it had, whose outbox row is done with.
    pub fn discard_unsent(&mut self, thread_id: &str, message_id: &str) -> Option<String> {
        let unsent = outgoing::take_unsent(self.thread_mut(thread_id)?, message_id)?;
        Some(unsent.client_message_id)
    }

    /// Take the server's answer to a send. `held` are conversations being deleted. Returns the
    /// conversation to store, if it is still in the list.
    pub fn confirm_sent<'a>(
        &'a mut self,
        held: impl IntoIterator<Item = &'a mut Thread>,
        thread_id: &str,
        sent: ChatMessage,
    ) -> Option<String> {
        let owner = crate::thread_delete::send_owner(&mut self.threads, held, thread_id, &sent.client_message_id);
        let (thread, held) = owner?;
        thread.preview.clone_from(&sent.text);
        thread.time.clone_from(&sent.time);
        let id = thread.id.clone();
        outgoing::confirm(thread, sent);
        (!held).then_some(id)
    }

    /// Mark a message that was not sent.
    pub fn send_failed<'a>(
        &'a mut self,
        held: impl IntoIterator<Item = &'a mut Thread>,
        thread_id: String,
        client_id: &str,
        delivery: DeliveryState,
    ) -> SendFailure {
        let open = self.selected().map(|open| open.id.clone());
        match crate::thread_delete::send_owner(&mut self.threads, held, &thread_id, client_id) {
            Some((thread, held)) => {
                let outcome = outgoing::mark_unsent(thread, client_id, delivery);
                let elsewhere = outcome == FailureOutcome::Marked && !held && open.as_ref() != Some(&thread.id);
                SendFailure { outcome, thread_id: thread.id.clone(), elsewhere }
            }
            None => SendFailure { outcome: FailureOutcome::NotShown, thread_id, elsewhere: false },
        }
    }
}

/// The message of a sent sticker.
pub fn sent_sticker(client_id: String, message_id: String, (sticker, category, kind): (u64, u64, u32)) -> ChatMessage {
    let id = if message_id.is_empty() { format!("out_{client_id}") } else { message_id };
    ChatMessage {
        id,
        client_message_id: client_id,
        sender: "Tôi".into(),
        text: "[Nhãn dán]".into(),
        time: crate::ui::clock(),
        is_outgoing: true,
        ts: crate::login::unix_now() * 1000,
        sticker_id: Some(sticker),
        sticker_cate_id: Some(category),
        sticker_type: Some(kind),
        ..Default::default()
    }
}

/// The failure of a send needs nothing more from its outbox row (the message is confirmed, or the
/// user retried or discarded its failed echo): drop the row.
pub fn ack_outbox(uin: &str, client_id: String) {
    if client_id.is_empty() {
        return;
    }
    let (db, uin) = (crate::store::db_path_for_account(uin), uin.to_owned());
    crate::store_jobs::shared().submit(db, "sending::ack_outbox", move |store| {
        crate::outbox::acknowledge(&store.conn, &uin, &client_id).map(|_| ())
    });
}

/// Text of a failed send that no message on screen shows.
pub struct Unsent {
    pub origin: AccountStamp,
    pub client_id: String,
    pub thread_id: String,
    pub text: String,
}

impl Unsent {
    /// Give the text back to its own conversation as the saved draft. The draft write and the
    /// deletion of the send's outbox row are one transaction on the store writer, which also refuses
    /// when a draft is saved there already; `reply` gets the answer as
    /// [`GuiEvent::OutboxDraftRecovered`]. Returns false, and changes nothing, when the place where
    /// the text would show is not empty (`is_free`): the row then stays and the text is offered
    /// again later.
    pub fn recover(
        self,
        is_free: bool,
        book: &mut RecoveryBook,
        reply: impl FnOnce(GuiEvent) + Send + 'static,
    ) -> bool {
        let Self { origin, client_id, thread_id, text } = self;
        // A send without an ID is known by its conversation.
        let key = if client_id.is_empty() { format!("~{thread_id}") } else { client_id.clone() };
        if book.was_restored(&key) {
            return true;
        }
        if !is_free {
            return false;
        }
        if !book.try_start(&key, &thread_id) {
            return true;
        }
        let db = crate::store::db_path_for_account(&origin.uin);
        let (uin, thread, body) = (origin.uin.clone(), thread_id.clone(), text.clone());
        let now = crate::login::unix_now();
        crate::store_jobs::shared().submit_with_reply(
            db,
            "sending::outbox_recover",
            move |store| store.recover_outbox_draft(&uin, &client_id, &thread, &body, now),
            move |result| {
                let result = result.map_err(|e| e.to_string());
                reply(GuiEvent::OutboxDraftRecovered { origin, client_id: key, thread_id, text, result });
            },
        );
        true
    }
}
