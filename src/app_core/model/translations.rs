//! Messages being translated.

use std::collections::HashMap;

use crate::app_core::worker::WorkerCmd;
use crate::chat::{is_vanished_message, translate_request_key, ChatMessage, Thread};
use crate::message_navigation::message_matches_reference;

/// The translations asked for and not answered yet.
#[derive(Debug, Default)]
pub struct Translations {
    /// Number of the newest request, by [`translate_request_key`].
    waiting: HashMap<String, u64>,
    asked: u64,
}

impl Translations {
    pub fn is_waiting(&self, thread_id: &str, message_id: &str) -> bool {
        self.waiting.contains_key(&translate_request_key(thread_id, message_id))
    }

    /// Keys of the messages being translated.
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.waiting.keys()
    }

    /// The request that translates `msg` into `target`, or `None` while one is on its way.
    pub fn ask(&mut self, thread_id: &str, msg: &ChatMessage, source: &str, target: &str) -> Option<WorkerCmd> {
        let key = translate_request_key(thread_id, &msg.id);
        if self.waiting.contains_key(&key) {
            return None;
        }
        self.asked += 1;
        self.waiting.insert(key, self.asked);
        Some(WorkerCmd::TranslateMessage {
            thread_id: thread_id.to_owned(),
            msg_id: msg.id.clone(),
            text: msg.text.clone(),
            target_lang: target.to_owned(),
            source_lang: source.to_owned(),
            generation: self.asked,
        })
    }

    /// The answer to request number `generation` came. Returns whether it is the awaited one; a
    /// failed request can be made again.
    pub fn answered(
        &mut self,
        threads: &mut [Thread],
        (thread_id, message_id): (&str, &str),
        generation: u64,
        text: Option<String>,
    ) -> bool {
        let key = translate_request_key(thread_id, message_id);
        if self.waiting.get(&key) != Some(&generation) {
            return false;
        }
        self.waiting.remove(&key);
        let thread = threads.iter_mut().find(|thread| thread.id == thread_id);
        let msg = thread.and_then(|t| t.messages.iter_mut().find(|m| message_matches_reference(m, message_id)));
        // The message may have disappeared in the meantime.
        if let Some(msg) = msg.filter(|msg| text.is_some() && !is_vanished_message(msg)) {
            msg.translation = text;
        }
        true
    }
}
