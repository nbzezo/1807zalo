//! Part 2 of the account-bound side-effects fix: every send command and every send result
//! carries the account it belongs to. Pure functions plus source scans (no network, no session).

use zalo_rust::account_bind::api_send_refusal;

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

const SENDS: [&str; 7] = [
    "SendMessage", "SendQuote", "Forward", "SendSticker", "PrepareAttachments", "SendAttachments", "SendVoice",
];

#[test]
fn api_refuses_sends_while_switching_or_for_another_account() {
    assert!(api_send_refusal(Some("1"), "1", false).is_none());
    assert!(api_send_refusal(Some("1"), "1", true).is_some());
    assert!(api_send_refusal(Some("1"), "2", false).is_some());
    assert!(api_send_refusal(None, "1", false).is_some());
}

#[test]
fn every_send_command_carries_its_account() {
    let worker = src("src/app_core/worker.rs");
    for v in SENDS {
        let def = between(&worker, &format!("\n    {v} {{\n"), "}");
        assert!(def.contains("origin: crate::account_manager::AccountStamp,"), "{v}");
        let gate = between(&worker, "fn send_origin(cmd: &WorkerCmd)", "\n}\n");
        assert!(gate.contains(&format!("WorkerCmd::{v} {{ origin, .. }}")), "{v} in send_origin");
    }
    let loop_gate = between(&worker, "if let Some(origin) = send_origin(&cmd) {", "handle_worker_cmd(&mut cx, cmd).await;");
    assert!(loop_gate.contains("*origin != crate::account_manager::active_stamp()"));
    assert!(loop_gate.contains("SWITCH_IN_PROGRESS.load("));
    assert!(loop_gate.contains("remove_file(voice_path)"), "a dropped voice note is cleaned up");
}

#[test]
fn send_tasks_recheck_the_account_after_taking_the_session() {
    let worker = src("src/app_core/worker.rs");
    for label in ["sticker send", "forward", "attachment send", "attachment caption", "voice send"] {
        assert!(worker.contains(&format!("stale_origin(&s, &origin, \"{label}\")")), "{label}");
    }
    let text = between(&worker, "async fn session_for_send(", "\n}\n");
    assert!(text.contains("stale_origin(&s, origin, \"text send\")"), "text send checks right before the request");
    let quote = between(&worker, "WorkerCmd::SendQuote {\n            origin,", "WorkerCmd::Forward {");
    let (record, lane, check, send) = (
        quote.find("begin_outbox(&origin,").unwrap(),
        quote.find("send_queue::lanes().submit(").unwrap(),
        quote.find("session_for_send(&session_clone, &origin, &gen).await else {").unwrap(),
        quote.find("send_quote_message_with_client_id(").unwrap(),
    );
    assert!(record < lane && lane < check && check < send, "a reply is recorded, queued and checked like a text");
    let att = between(&worker, "stale_origin(&s, &origin, \"attachment send\") {", "}");
    assert!(att.contains("break;"), "remaining attachments stop at the first stale step");
    assert!(!worker.contains("(guard.clone(), crate::account_manager::active_stamp())"), "sends use the command's stamp");
}

#[test]
fn scripts_and_quick_replies_stamp_their_sends() {
    let stickers = src("src/app_core/model/stickers.rs");
    assert!(stickers.contains("WorkerCmd::SendSticker {\n        origin,"));
    let sending = src("src/app_core/model/sending.rs");
    assert!(sending.contains("None => WorkerCmd::SendMessage { origin, client_id"));
    assert!(sending.contains("let command = message.command(origin);"));
    let popup = src("src/app_core/model/corner_popup.rs");
    assert!(popup.contains("self.send_text(message, echo, origin);"));
    assert!(sending.contains("Some(quoted) => WorkerCmd::SendQuote { origin, client_id"));
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("let _ = wtx.send(WorkerCmd::SendMessage {\n                                                        origin: origin.clone(),"));
}

#[test]
fn local_api_maps_refusals_to_409() {
    let api = src("src/api_mcp.rs");
    assert_eq!(api.matches("if let Some(reason) = api_send_refusal_for(&s, &requested) {").count(), 2);
    assert!(api.contains("409 => \"409 Conflict\","));
}

#[test]
fn round_one_fixes() {
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("stale_origin(&s, &origin, \"ami sticker send\")"));
    let so = between(&worker, "pub(crate) fn stale_origin(", "\n}\n");
    assert!(so.contains("SWITCH_IN_PROGRESS.load("), "no send starts while a switch runs");
    let df = between(&worker, "fn dropped_send_failure(cmd: &WorkerCmd)", "\n}\n");
    assert!(df.contains("Some(stale_send_failure(origin, client_id, thread_id, text))"));
    assert!(between(&worker, "fn stale_send_failure(", "\n}\n").contains("Tài khoản đã đổi, tin chưa được gửi."));
    assert!(worker.contains("if let Some(failed) = dropped_send_failure(&cmd) {"));
    assert!(worker.contains("WorkerCmd::PickAttachments { origin, to_id, mode } => {"));
    assert!(worker.contains("unmarked.push((origin.clone(), db_path.clone(), item.id, None));"), "a sent-but-unmarked row is retried");
    let api = src("src/api_mcp.rs");
    assert!(api.contains("if crate::account_manager::active_stamp() != *requested {"));
}

#[test]
fn round_two_fixes() {
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("WorkerCmd::TriggerScreenshot { origin, to_id } => {"));
    assert!(worker.contains("WorkerCmd::ParseLinkPreview { origin, url } => {"));
    assert!(worker.contains("stale_origin(&s, &origin, \"link preview\")"));
    let att = between(&worker, "stale_origin(&s, &origin, \"attachment send\") {", "let layout");
    assert!(att.contains("stopped = true;") && att.find("break;") < att.find("Đang tải lên"), "progress only after the check");
    assert!(worker.contains("if !stopped && caption_idx.is_none()"), "no caption after a stopped batch");
    let voice = between(&worker, "stale_origin(&s, &origin, \"voice send\") {", "let path_clone");
    assert!(voice.contains("Đang tải lên và gửi tin nhắn thoại"), "voice progress after the check");
    assert_eq!(worker.matches("stale_send_failure(&origin, ").count(), 4, "text (before and after the preview wait), quote and contact card settle their echo");
    let sched = between(&worker, "let mut settled = Vec::new();", "let origin = crate::account_manager::active_stamp();");
    assert!(sched.contains("GuiEvent::ScheduledListUpdated"));
    let api = src("src/api_mcp.rs");
    for arm in ["\"zalo_send_message\" => {\n", "\"zalo_send_file\" => {\n"] {
        let body = between(&api, arm, "session.lock().await");
        assert!(body.contains("let requested = crate::account_manager::active_stamp();"), "{arm}");
    }
}

#[test]
fn round_three_fixes() {
    let worker = src("src/app_core/worker.rs");
    let ok = between(&worker, "let _ = gui_tx.send(GuiEvent::AccountSwitched {", "WorkerCmd::WipeLocalData");
    assert!(!ok.contains("finish_switch("), "the worker keeps the flag up after a successful switch");
    assert!(!worker.contains("GuiEvent::StatusUpdate(format!(\n                                        \"⏳ Đang tải lên"));
    assert!(worker.contains("unmarked.push((origin.clone(), db_path.clone(), item.id,"));
    assert!(worker.contains("GuiEvent::ScheduledListUpdated { origin });"), "a retry reports with its own stamp");
    let df = between(&worker, "fn dropped_send_failure(cmd: &WorkerCmd)", "\n}\n");
    assert!(df.contains("client_id.unwrap_or_else(crate::chat::next_client_message_id)"), "sends without echo still return their text");
}
