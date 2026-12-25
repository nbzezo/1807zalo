//! T3: editing a message (recall + resend) must stop when the recall fails, and never lose text.

use zalo_rust::chat::ChatMessage;
use zalo_rust::message_edit::{
    fail_toast, next_step, recover, EditFailStage, EditStep, Place, RecallResult, Recovery,
};
use zalo_rust::message_model::DeliveryState;
use zalo_rust::outgoing::can_edit;

fn sent(id: &str, delivery: DeliveryState) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        text: "cũ".into(),
        is_outgoing: true,
        ts: 1_000,
        delivery,
        ..Default::default()
    }
}

#[test]
fn can_edit_needs_a_confirmed_server_id() {
    for ok in [DeliveryState::ServerAccepted, DeliveryState::Delivered, DeliveryState::Read, DeliveryState::Unknown] {
        assert!(can_edit(&sent("7712345", ok)), "{ok:?}");
    }
    for id in ["", "out_123", "local_9"] {
        assert!(!can_edit(&sent(id, DeliveryState::ServerAccepted)), "id {id:?}");
    }
    for bad in [DeliveryState::Pending, DeliveryState::DeliveryUnknown, DeliveryState::Failed] {
        assert!(!can_edit(&sent("7712345", bad)), "{bad:?}");
    }
}

#[test]
fn only_a_clean_recall_sends_the_replacement() {
    assert_eq!(next_step(RecallResult::Ok), EditStep::SendReplacement);
    assert_eq!(next_step(RecallResult::ServerError(-201)), EditStep::Stop);
    assert_eq!(next_step(RecallResult::Transport), EditStep::Stop);
    assert_eq!(next_step(RecallResult::Unrecognized), EditStep::Stop);
}

#[test]
fn toasts_match_the_plan() {
    assert_eq!(fail_toast(EditFailStage::NotEditable), "Chưa thể sửa tin này vì máy chủ chưa xác nhận đã nhận tin.");
    assert_eq!(
        fail_toast(EditFailStage::RecallFailed),
        "Không sửa được tin nhắn vì thu hồi tin cũ thất bại. Nội dung mới vẫn được giữ lại."
    );
    assert_eq!(
        fail_toast(EditFailStage::ResendFailed),
        "Đã thu hồi tin cũ nhưng gửi nội dung mới thất bại. Nội dung mới đã được giữ lại trong ô soạn."
    );
}

const NEW: &str = "nội dung mới";
const TYPED: &str = "đang gõ dở";
const DRAFT: &str = "nháp của nhóm kia";

/// Every text that existed before the failure is still somewhere after it.
fn keeps(recovery: &Recovery, texts: &[&str]) {
    let all = match recovery {
        Recovery::ReEnterEdit { composer, stash } => format!("{composer}\n{stash}"),
        Recovery::Composer(t) | Recovery::EditStash(t) | Recovery::ThreadDraft(t) => t.clone(),
    };
    for t in texts {
        assert!(all.contains(t), "{t:?} lost in {recovery:?}");
    }
}

#[test]
fn recall_failures_reopen_the_edit_in_the_same_thread() {
    for stage in [EditFailStage::NotEditable, EditFailStage::RecallFailed] {
        let r = recover(stage, Place::Active { composer: "" }, NEW);
        assert_eq!(r, Recovery::ReEnterEdit { composer: NEW.into(), stash: String::new() });
        let r = recover(stage, Place::Active { composer: TYPED }, NEW);
        assert_eq!(r, Recovery::ReEnterEdit { composer: NEW.into(), stash: TYPED.into() });
    }
}

#[test]
fn resend_failure_puts_the_text_in_the_composer() {
    let r = recover(EditFailStage::ResendFailed, Place::Active { composer: "" }, NEW);
    assert_eq!(r, Recovery::Composer(NEW.into()));
    let r = recover(EditFailStage::ResendFailed, Place::Active { composer: TYPED }, NEW);
    assert_eq!(r, Recovery::Composer(format!("{TYPED}\n\n{NEW}")));
}

#[test]
fn other_thread_gets_the_text_in_its_draft() {
    for stage in [EditFailStage::NotEditable, EditFailStage::RecallFailed, EditFailStage::ResendFailed] {
        assert_eq!(recover(stage, Place::Other { draft: "" }, NEW), Recovery::ThreadDraft(NEW.into()));
        assert_eq!(
            recover(stage, Place::Other { draft: DRAFT }, NEW),
            Recovery::ThreadDraft(format!("{DRAFT}\n\n{NEW}"))
        );
    }
}

#[test]
fn editing_another_message_keeps_both_texts() {
    for stage in [EditFailStage::NotEditable, EditFailStage::RecallFailed, EditFailStage::ResendFailed] {
        for stash in ["", TYPED] {
            let r = recover(stage, Place::ActiveEditingOther { stash }, NEW);
            keeps(&r, &[stash, NEW]);
            assert!(matches!(r, Recovery::EditStash(_)), "{r:?}");
        }
    }
}

#[test]
fn no_text_is_ever_lost() {
    for stage in [EditFailStage::NotEditable, EditFailStage::RecallFailed, EditFailStage::ResendFailed] {
        for (place, before) in [
            (Place::Active { composer: "" }, ""),
            (Place::Active { composer: TYPED }, TYPED),
            (Place::Other { draft: "" }, ""),
            (Place::Other { draft: DRAFT }, DRAFT),
        ] {
            keeps(&recover(stage, place, NEW), &[before, NEW]);
        }
    }
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

fn window(s: &str, at: usize, len: usize) -> &str {
    let mut end = (at + len).min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[at..end]
}

#[test]
fn edit_commit_no_longer_ignores_the_recall_result() {
    let worker = src("src/app_core/worker.rs");
    let arm = worker.find("WorkerCmd::EditMessageCommit {\n            origin,").expect("edit arm carries origin");
    let body = window(&worker, arm, 9000);
    let end = body.find("WorkerCmd::SendSticker").unwrap_or(body.len());
    let body = &body[..end];
    assert!(!body.contains("let _ =\n                                        crate::chat::recall_message"), "{body}");
    assert!(!body.contains("let _ = crate::chat::recall_message"), "{body}");
    assert!(body.contains("can_edit(&old_msg)"), "worker re-checks editability");
    assert!(body.contains("EditFailStage::RecallFailed"));
    assert!(body.contains("EditFailStage::ResendFailed"));
    assert!(!body.contains("local_only"), "the skip-recall branch is gone");
}

#[test]
fn gui_wires_edit_failures() {
    let gui = src("src/gui.rs");
    assert!(gui.contains("GuiEvent::EditFailed {"));
    let arrivals = src("src/app_core/model/arrivals.rs");
    let changes = arrivals.find("fn changes_message_data(").unwrap();
    assert!(window(&arrivals, changes, 1500).contains("GuiEvent::EditFailed { stage: crate::message_edit::EditFailStage::ResendFailed, .. }"));
    let ws = src("src/gui/workspace.rs");
    let send = ws.find("tx.send(WorkerCmd::EditMessageCommit {").expect("edit commit send");
    let after = window(&ws, send, 2400);
    assert!(after.contains("Chưa gửi được yêu cầu sửa tin. Vui lòng thử lại."), "{after}");
    assert!(ws.contains("crate::outgoing::can_edit(&m)"), "menu hides Sửa for unconfirmed messages");
}

#[test]
fn client_only_identity_is_not_editable() {
    let mut m = sent("client-only", DeliveryState::Unknown);
    m.client_message_id = "client-only".into();
    assert!(!can_edit(&m), "a bare client id cannot be recalled");
    m.wire_ref.server_id = Some(serde_json::json!("server-a"));
    assert!(!can_edit(&m), "recall would still send the client id");
    let mut zero = sent("0", DeliveryState::Unknown);
    zero.wire_ref.server_id = Some(serde_json::json!(0));
    assert!(!can_edit(&zero));
    let mut real = sent("server-a", DeliveryState::Unknown);
    real.client_message_id = "client-a".into();
    assert!(can_edit(&real), "a server id different from the client id is editable");
}

#[test]
fn unchanged_edit_sends_nothing_and_keeps_composer_state() {
    let ws = src("src/gui/workspace.rs");
    let at = ws.find("let editing = self.acct.composer.editing_message.take();").unwrap();
    let start = at.saturating_sub(800);
    let mut s = start;
    while !ws.is_char_boundary(s) {
        s += 1;
    }
    let flow = window(&ws, s, 5200);
    assert!(flow.contains("let typed = std::mem::take(&mut self.acct.composer.input_message);"), "{flow}");
    assert!(flow.contains("self.acct.composer.replying_to = quoted;"));
    assert!(flow.contains("(text.is_empty() || text == em.old_text.trim())"));
    assert!(flow.contains("self.acct.composer.input_message = typed;"), "channel failure restores the untrimmed text");
    let gui = src("src/gui.rs");
    let ev = gui.find("GuiEvent::EditFailed { origin, thread_id, old_msg_id, new_text, mentions, stage, reason } => {").unwrap();
    assert!(window(&gui, ev, 700).contains("self.status_msg = crate::message_edit::fail_toast(stage).to_string();"));
}

#[test]
fn empty_submit_reaches_the_edit_cancel_branch() {
    let ws = src("src/gui/workspace.rs");
    let at = ws.find("let can_send = !self.acct.composer.input_message.trim().is_empty()").unwrap();
    assert!(window(&ws, at, 300).contains("|| self.acct.composer.editing_message.is_some();"));
}

#[test]
fn only_an_explicit_zero_error_code_is_a_successful_recall() {
    use serde_json::json;
    use zalo_rust::message_edit::classify_recall;
    assert_eq!(classify_recall(&json!({"error_code": 0, "data": {}})), RecallResult::Ok);
    assert_eq!(classify_recall(&json!({"error_code": "0"})), RecallResult::Ok);
    assert_eq!(classify_recall(&json!({"error_code": -201})), RecallResult::ServerError(-201));
    for odd in [json!("<html>bad gateway</html>"), json!({}), json!({"error_code": null}), json!(null)] {
        assert_eq!(classify_recall(&odd), RecallResult::Unrecognized, "{odd}");
        assert_eq!(next_step(classify_recall(&odd)), EditStep::Stop);
    }
}

#[test]
fn edit_mode_never_sends_attachments_or_stickers() {
    let ws = src("src/gui/workspace.rs");
    let att = ws.find("&& !self.acct.composer.pending_attachments.is_empty()\n                                        && self.acct.composer.editing_message.is_none()");
    assert!(att.is_some(), "attachments wait while editing");
    assert!(ws.contains("if enter_pressed && self.acct.composer.editing_message.is_none() {\n                                        if let Some(sel) = self.acct.composer.composer_sticker_selected {"));
}

#[test]
fn replacement_send_also_needs_an_explicit_success() {
    let worker = src("src/app_core/worker.rs");
    let arm = worker.find("WorkerCmd::EditMessageCommit {\n            origin,").unwrap();
    let body = window(&worker, arm, 9000);
    let body = &body[..body.find("WorkerCmd::SendSticker").unwrap_or(body.len())];
    assert_eq!(body.matches("crate::message_edit::classify_recall(&resp)").count(), 2, "{body}");
    assert!(!body.contains("resp_error_code("), "{body}");
}
