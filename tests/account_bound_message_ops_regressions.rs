//! Part 3 of the account-bound side-effects fix: message actions (react, delete for me, recall,
//! pin, poll vote, edit) carry the account they belong to. Source scans only (no network).

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let a = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let b = s[a..].find(end).map(|b| a + b).unwrap_or_else(|| panic!("missing {end}"));
    &s[a..b]
}

const OPS: [(&str, &str); 5] = [
    ("React", "reaction"),
    ("DeleteForMe", "delete for me"),
    ("RecallMessage", "recall"),
    ("PinMessage", "pin message"),
    ("VotePoll", "poll vote"),
];
const RESULTS: [&str; 5] = ["Reacted", "MessageDeleted", "MessageRecalled", "MessagePinResult", "PollVoted"];

#[test]
fn every_message_op_carries_its_account_and_is_gated() {
    let worker = src("src/app_core/worker.rs");
    let gate = between(&worker, "fn send_origin(cmd: &WorkerCmd)", "\n}\n");
    for (v, label) in OPS {
        let def = between(&worker, &format!("\n    {v} {{\n"), "}");
        assert!(def.contains("origin: crate::account_manager::AccountStamp,"), "{v}");
        assert!(gate.contains(&format!("WorkerCmd::{v} {{ origin, .. }}")), "{v} gated at dequeue");
        let arm = between(&worker, &format!("WorkerCmd::{v} {{\n"), "tokio::spawn(async move {");
        assert!(arm.contains("origin,"), "{v} arm binds origin");
        assert!(worker.contains(&format!("stale_origin(&s, &origin, \"{label}\")")), "{v} re-checks the session");
    }
    assert!(gate.contains("WorkerCmd::EditMessageCommit { origin, .. }"));
}

#[test]
fn optimistic_ops_are_rolled_back_when_dropped() {
    let worker = src("src/app_core/worker.rs");
    let df = between(&worker, "fn dropped_send_failure(cmd: &WorkerCmd)", "\n}\n");
    for v in ["PinMessage", "VotePoll", "EditMessageCommit"] {
        assert!(df.contains(&format!("WorkerCmd::{v} {{")), "{v}");
    }
}

#[test]
fn edit_checks_before_recall_and_before_resend() {
    let worker = src("src/app_core/worker.rs");
    let edit = between(&worker, "WorkerCmd::EditMessageCommit {\n", "WorkerCmd::SendSticker {");
    let before = edit.find("stale_origin(&s, &origin, \"edit recall\")").unwrap();
    let recall = edit.find("crate::chat::recall_message(").unwrap();
    let resend_check = edit.find("stale_origin(&s, &origin, \"edit resend\")").unwrap();
    let resend = edit.find("send_group_message_with_client_id").unwrap();
    assert!(before < recall && recall < resend_check && resend_check < resend);
    let after = between(edit, "stale_origin(&s, &origin, \"edit resend\")", "return;");
    assert!(after.contains("EditFailStage::ResendFailed"), "text comes back once the old message is gone");
}

#[test]
fn every_message_op_result_is_stamped_and_filtered() {
    let gui = src("src/gui.rs");
    let events = src("src/app_core/events.rs");
    let def = between(&events, "pub enum GuiEvent {", "\n}\n");
    for v in RESULTS {
        let body = between(def, &format!("\n    {v} {{"), "}");
        assert!(body.contains("origin: crate::account_manager::AccountStamp,"), "{v}");
        assert!(
            gui.contains(&format!("GuiEvent::{v} {{ ref origin, .. }} if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {{}}")),
            "{v} filtered"
        );
    }
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("async fn apply_recalled(origin: &crate::account_manager::AccountStamp,"));
}

#[test]
fn gui_stamps_every_message_op() {
    let mut sites = 0;
    for p in ["src/gui.rs", "src/gui/workspace.rs", "src/gui/poll_card.rs", "src/gui/reactions_dialog.rs", "src/gui/modals.rs", "src/gui/messages.rs"] {
        let s = src(p);
        for (v, _) in OPS {
            let pat = format!("WorkerCmd::{v} {{");
            for (i, _) in s.match_indices(&pat) {
                let tail: String = s[i + pat.len()..].chars().take(160).collect();
                assert!(tail.trim_start().starts_with("origin"), "{p}: {v} without origin");
                sites += 1;
            }
        }
    }
    assert!(sites >= 6, "message op sites found: {sites}");
}

#[test]
fn op_errors_are_shown_only_to_their_account() {
    let worker = src("src/app_core/worker.rs");
    for v in ["React", "DeleteForMe", "RecallMessage"] {
        let arm = between(&worker, &format!("WorkerCmd::{v} {{\n"), "\n        WorkerCmd::");
        assert!(!arm.contains("GuiEvent::StatusUpdate("), "{v} status is stamped");
    }
}

#[test]
fn round_one_fixes() {
    let worker = src("src/app_core/worker.rs");
    assert_eq!(worker.matches("GuiEvent::PollDetailLoaded { origin, poll_id, result }").count(), 2);
    assert!(worker.contains("stale_origin(&s, &origin, \"poll detail\")"));
    let gui = src("src/gui.rs");
    assert!(gui.contains("GuiEvent::PollDetailLoaded { ref origin, .. } if !crate::account_bind::result_applies("));
    let df = between(&worker, "fn dropped_send_failure(cmd: &WorkerCmd)", "\n}\n");
    assert!(df.contains("topic_id: topic_id.clone(),"), "a dropped unpin keeps its board topic");
    let edit = between(&worker, "stale_origin(&s, &origin, \"edit resend\")", "return;");
    assert!(edit.contains("keep_unsent_as_draft(&origin, &to_id, &new_text).await;"));
    let keep = between(&worker, "async fn keep_unsent_as_draft(", "\n}\n");
    assert!(keep.contains("db_path_for_account(&origin.uin)") && keep.contains("set_draft_if_blank(&tid"), "saved in the origin account, never over a draft");
}

#[test]
fn stopped_text_never_overwrites_a_draft() {
    let mut store = zalo_rust::store::MessageStore::open(":memory:").unwrap();
    assert!(store.set_draft_if_blank("t1", "sửa mới", 1).unwrap());
    assert_eq!(store.get_draft("t1").unwrap().text, "sửa mới");
    store.set_draft("t2", "đang gõ", "", 1).unwrap();
    assert!(!store.set_draft_if_blank("t2", "sửa mới", 2).unwrap());
    assert_eq!(store.get_draft("t2").unwrap().text, "đang gõ");
    store.set_draft("t3", "", "reply:1", 1).unwrap();
    assert!(store.set_draft_if_blank("t3", "sửa mới", 2).unwrap());
    let d = store.get_draft("t3").unwrap();
    assert_eq!((d.text.as_str(), d.reply_ref.as_str()), ("sửa mới", "reply:1"), "a blank draft keeps its reply");
    assert!(!store.set_draft_if_blank("t4", "  ", 2).unwrap());
}

#[test]
fn round_two_fixes() {
    let gui = src("src/gui.rs");
    let pin = between(&gui, "GuiEvent::MessagePinResult {\n                origin: _,", "let msg = format!(\"⚠️ Không ghim được");
    assert!(pin.contains("self.pin_tracker.settle("), "a refused call settles to the confirmed state, topic kept (tests/pin_pending_regressions.rs)");
    let card = src("src/gui/poll_card.rs");
    assert_eq!(card.matches("WorkerCmd::FetchPoll { origin: crate::account_manager::AccountStamp::new(").count(), 2);
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("WorkerCmd::FetchPoll { origin, poll_id } => {"));
    let refused = between(&worker, "stale_origin(&s, &origin, \"poll detail\")", "return;");
    assert!(refused.contains("GuiEvent::PollDetailLoaded {"), "a refused fetch ends the loading state");
}

#[test]
fn round_three_fixes() {
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("if voted && !stale_origin(&s, &origin, \"poll refresh\") {"));
    let mut store = zalo_rust::store::MessageStore::open(":memory:").unwrap();
    store.set_draft("t5", "\n\t", "reply:2", 1).unwrap();
    assert!(store.set_draft_if_blank("t5", "sửa mới", 2).unwrap(), "a whitespace-only draft counts as blank");
}
