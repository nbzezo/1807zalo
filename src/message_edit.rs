//! Editing a sent message is a recall followed by a new send. This module holds the decisions
//! around it that do not need the network or the GUI, so they can be tested on their own.

/// Where an edit stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditFailStage {
    /// The message has no confirmed server id, so it cannot be recalled.
    NotEditable,
    /// The recall failed; nothing was sent and the old message is unchanged.
    RecallFailed,
    /// The old message was recalled but the new text could not be sent.
    ResendFailed,
}

/// Outcome of the recall request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecallResult {
    Ok,
    /// The server answered with an error code.
    ServerError(i64),
    /// The request did not complete.
    Transport,
    /// The server answered with something that is not a recognisable result.
    Unrecognized,
}

/// Classify a decrypted recall (or replacement send) response: only an explicit `error_code` of 0
/// counts as success.
pub fn classify_recall(resp: &serde_json::Value) -> RecallResult {
    let code = resp.get("error_code").and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
    });
    match code {
        Some(0) => RecallResult::Ok,
        Some(code) => RecallResult::ServerError(code),
        None => RecallResult::Unrecognized,
    }
}

/// What to do after the recall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditStep {
    SendReplacement,
    Stop,
}

/// Only a recall the server accepted may be followed by the replacement, or the text is sent twice.
pub fn next_step(recall: RecallResult) -> EditStep {
    match recall {
        RecallResult::Ok => EditStep::SendReplacement,
        RecallResult::ServerError(_) | RecallResult::Transport | RecallResult::Unrecognized => EditStep::Stop,
    }
}

/// Error toast for a failed edit.
pub fn fail_toast(stage: EditFailStage) -> &'static str {
    match stage {
        EditFailStage::NotEditable => "Chưa thể sửa tin này vì máy chủ chưa xác nhận đã nhận tin.",
        EditFailStage::RecallFailed => {
            "Không sửa được tin nhắn vì thu hồi tin cũ thất bại. Nội dung mới vẫn được giữ lại."
        }
        EditFailStage::ResendFailed => {
            "Đã thu hồi tin cũ nhưng gửi nội dung mới thất bại. Nội dung mới đã được giữ lại trong ô soạn."
        }
    }
}

/// Where the user is when the failure arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// The edit's thread is open and no other message is being edited.
    Active { composer: &'a str },
    /// The edit's thread is open but another message is being edited; `stash` is the draft that
    /// edit put aside.
    ActiveEditingOther { stash: &'a str },
    /// Another thread is open; `draft` is the edit thread's saved draft.
    Other { draft: &'a str },
}

/// Where the new text goes, with everything that was there before kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// Edit the same message again: the composer shows `composer`, and `stash` is put aside as the
    /// draft to restore when the edit ends.
    ReEnterEdit { composer: String, stash: String },
    /// Replace the composer text.
    Composer(String),
    /// Replace the draft put aside by the edit in progress.
    EditStash(String),
    /// Replace the edit thread's saved draft.
    ThreadDraft(String),
}

/// `existing` followed by `new` after a blank line, or just `new` when `existing` is blank.
pub fn append(existing: &str, new: &str) -> String {
    if existing.trim().is_empty() {
        new.to_string()
    } else {
        format!("{existing}\n\n{new}")
    }
}

/// Decide where `new_text` goes after a failed edit.
pub fn recover(stage: EditFailStage, place: Place<'_>, new_text: &str) -> Recovery {
    match place {
        Place::Active { composer } => match stage {
            EditFailStage::NotEditable | EditFailStage::RecallFailed => Recovery::ReEnterEdit {
                composer: new_text.to_string(),
                stash: composer.to_string(),
            },
            EditFailStage::ResendFailed => Recovery::Composer(append(composer, new_text)),
        },
        Place::ActiveEditingOther { stash } => Recovery::EditStash(append(stash, new_text)),
        Place::Other { draft } => Recovery::ThreadDraft(append(draft, new_text)),
    }
}
