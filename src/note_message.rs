//! Editable message imports retain references, never remote attachment payloads.
use crate::{
    chat::ChatMessage,
    personal_notes::{MessageSource, NoteAttachment, PersonalNote},
};
use anyhow::{bail, Result};

/// A metadata-only snapshot of loaded history; selection revalidates live messages.
pub struct ConversationFiles {
    account: String,
    nonce: u64,
    pub threads: Vec<(String, String)>,
    pub sources: Vec<MessageSource>,
}

pub fn is_attachment(message: &ChatMessage) -> bool {
    matches!(
        message.kind,
        crate::message_model::MessageKind::File
            | crate::message_model::MessageKind::Video
            | crate::message_model::MessageKind::Photo
            | crate::message_model::MessageKind::Voice
    ) || matches!(
        message.link_src.as_deref(),
        Some("Tập tin Zalo") | Some("Video Zalo")
    ) || ["[Tập tin]", "[Video]", "[Tin nhắn thoại]"]
        .iter()
        .any(|prefix| message.text.starts_with(prefix))
}

impl ConversationFiles {
    pub fn new(account: &str, nonce: u64, threads: &[crate::chat::Thread]) -> Self {
        let mut snapshot = Self {
            account: account.into(),
            nonce,
            threads: Vec::new(),
            sources: Vec::new(),
        };
        let mut seen = std::collections::HashSet::new();
        for thread in threads {
            snapshot
                .threads
                .push((thread.id.clone(), thread.name.clone()));
            for message in &thread.messages {
                if !is_attachment(message) {
                    continue;
                }
                if let Ok(import) = MessageImport::new(account, &thread.id, message, true) {
                    if seen.insert((thread.id.clone(), import.source.message_id.clone())) {
                        snapshot.sources.push(import.source);
                    }
                }
            }
        }
        snapshot
    }

    pub fn matches<'a>(&'a self, thread: &str, query: &str) -> Vec<&'a MessageSource> {
        let query = query.trim().to_lowercase();
        self.sources
            .iter()
            .filter(|source| {
                source.thread_id == thread && source.display_name.to_lowercase().contains(&query)
            })
            .collect()
    }

    pub fn attach(
        &self,
        note: &mut PersonalNote,
        nonce: u64,
        threads: &[crate::chat::Thread],
        source: &MessageSource,
    ) -> Result<()> {
        if note.account_id != self.account || nonce != self.nonce || !self.sources.contains(source)
        {
            bail!("Lượt chọn tệp không còn hợp lệ. Hãy đóng và mở lại hộp chọn.");
        }
        let mut matching = threads
            .iter()
            .filter(|thread| thread.id == source.thread_id);
        let thread = matching.next().ok_or_else(|| {
            anyhow::anyhow!("Chưa tải được hội thoại. Hãy đồng bộ rồi tải lại danh sách.")
        })?;
        if matching.next().is_some() {
            bail!("Hội thoại có định danh trùng. Hãy đồng bộ rồi thử lại.");
        }
        let message = crate::message_navigation::unique_reference_index(&thread.messages, &source.message_id)
            .and_then(|index| thread.messages.get(index))
            .ok_or_else(|| anyhow::anyhow!("Chưa xác định được tin gốc duy nhất. Hãy tải thêm lịch sử hoặc đồng bộ rồi tải lại danh sách."))?;
        if !is_attachment(message) {
            bail!("Tin gốc không còn là tệp. Hãy tải lại danh sách.");
        }
        MessageImport::new(&self.account, &source.thread_id, message, true)?.apply(note)
    }
}

#[derive(Clone)]
pub struct MessageImport {
    pub account: String,
    pub source: MessageSource,
    pub text: String,
    pub is_file: bool,
}

/// RAM recovery only: forced identity changes must not move edits to another owner.
#[derive(Default)]
pub struct ImportRecovery {
    pending: crate::ui_core::put_aside::PutAside<(MessageImport, String)>,
}

impl ImportRecovery {
    pub fn retain(&mut self, import: MessageImport, initial_text: String) {
        if import.text != initial_text {
            self.pending.push((import, initial_text));
        }
    }

    pub fn take(&mut self, account: &str) -> Option<(MessageImport, String)> {
        self.take_shown(account, true, |_| false)
    }

    /// The first one of `account` that is not `hidden`. One that was waits for its page to be `on_page`.
    pub fn take_shown(
        &mut self,
        account: &str,
        on_page: bool,
        hidden: impl Fn(&MessageImport) -> bool,
    ) -> Option<(MessageImport, String)> {
        self.pending.take(on_page, |(import, _)| import.account == account, |(import, _)| hidden(import))
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

pub fn unavailable(message: &ChatMessage) -> bool {
    matches!(
        message.kind,
        crate::message_model::MessageKind::Recall | crate::message_model::MessageKind::Delete
    ) || message.text.trim() == crate::chat::VANISH_EXPIRED_TEXT
        || message.text.trim() == "[Tin nhắn đã thu hồi]"
        || message.text.starts_with("[Đã thu hồi]")
}

impl MessageImport {
    pub fn new(account: &str, thread: &str, message: &ChatMessage, is_file: bool) -> Result<Self> {
        if account.trim().is_empty() || thread.trim().is_empty() || unavailable(message) {
            bail!("Tin nhắn nguồn không khả dụng");
        }
        let message_id = [&message.id, &message.client_message_id]
            .into_iter()
            .find(|id| !id.trim().is_empty() && !id.bytes().all(|b| b == b'0'))
            .ok_or_else(|| anyhow::anyhow!("Tin nhắn chưa có định danh để liên kết"))?;
        let display_name = if is_file {
            message
                .link_title
                .as_deref()
                .filter(|title| !title.trim().is_empty())
                .unwrap_or("Tệp hội thoại")
        } else {
            "Tin nhắn văn bản"
        };
        Ok(Self {
            account: account.into(),
            source: MessageSource {
                thread_id: thread.into(),
                message_id: message_id.clone(),
                file_id: None,
                display_name: display_name.into(),
            },
            text: if is_file {
                String::new()
            } else {
                message.text.clone()
            },
            is_file,
        })
    }

    /// Validate before changing anything, including on a stale account or trash target.
    pub fn apply(&self, note: &mut PersonalNote) -> Result<()> {
        if note.account_id != self.account || note.deleted_at_ms.is_some() {
            bail!("Không thể thêm vào ghi chú của tài khoản khác hoặc trong thùng rác");
        }
        if !self.text.is_empty() {
            if !note.body.is_empty() {
                note.body.push_str("\n\n");
            }
            note.body.push_str(&self.text);
        }
        if note.source.is_none() && !self.is_file {
            note.source = Some(self.source.clone());
        } else if note.source.as_ref() != Some(&self.source)
            && !note.attachments.iter().any(
                |a| matches!(a, NoteAttachment::Conversation { source } if source == &self.source),
            )
        {
            note.attachments.push(NoteAttachment::Conversation {
                source: self.source.clone(),
            });
        }
        Ok(())
    }
}
