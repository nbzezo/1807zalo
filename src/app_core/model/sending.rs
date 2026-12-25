//! Messages on their way out: shown at once as "being sent", then confirmed or marked as failed.

use crate::account_manager::AccountStamp;
use crate::app_core::model::threads::ThreadDataState;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::chat::{ChatMessage, Thread};
use crate::message_model::DeliveryState;
use crate::outgoing::{self, FailureOutcome};
use crate::outgoing_mentions::{of_message, wire_mentions, OutgoingMention};

/// A text message to send.
pub struct Outgoing {
    pub client_id: u64,
    pub thread_id: String,
    pub is_group: bool,
    pub text: String,
    pub quoted: Option<ChatMessage>,
    pub mentions: Vec<OutgoingMention>,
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
        Self { client_id, thread_id: thread_id.to_owned(), is_group, text, quoted, mentions }
    }

    /// The message to show until the server answers.
    pub fn echo(&self) -> ChatMessage {
        let key = self.client_id.to_string();
        let mut echo = outgoing::sent_message(&key, "", self.text.clone(), self.quoted.as_ref());
        let tagged = wire_mentions(&self.text, &self.mentions);
        if self.is_group && !tagged.is_empty() {
            echo.wire_ref.fields.insert("mentions".into(), serde_json::Value::Array(tagged));
        }
        echo
    }

    pub fn command(self, origin: AccountStamp) -> WorkerCmd {
        let Self { client_id, thread_id: to_id, is_group, text, quoted, mentions } = self;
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
        let mentions = of_message(&unsent);
        let message = Outgoing::new(thread_id, is_group, unsent.text, quoted, mentions);
        Ok(Some((message, unsent.client_message_id)))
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
