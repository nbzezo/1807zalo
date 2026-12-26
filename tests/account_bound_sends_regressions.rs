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
const RESULTS: [&str; 8] = [
    "MessageSent", "QuoteSent", "SendFailed", "AttachmentSent", "StickerSent", "ForwardFinished",
    "AttachmentsPrepared", "ScheduledListUpdated",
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
    for label in ["sticker send", "quote send", "forward", "attachment send", "attachment caption", "voice send"] {
        assert!(worker.contains(&format!("stale_origin(&s, &origin, \"{label}\")")), "{label}");
    }
    let text = between(&worker, "async fn session_for_send(", "\n}\n");
    assert!(text.contains("stale_origin(&s, origin, \"text send\")"), "text send checks right before the request");
    let att = between(&worker, "stale_origin(&s, &origin, \"attachment send\") {", "}");
    assert!(att.contains("break;"), "remaining attachments stop at the first stale step");
    assert!(!worker.contains("(guard.clone(), crate::account_manager::active_stamp())"), "sends use the command's stamp");
}

#[test]
fn every_send_result_carries_and_is_filtered_by_its_account() {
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
}

#[test]
fn gui_and_background_producers_stamp_their_sends() {
    let mut sites = 0;
    for p in [
        "src/gui.rs",
        "src/gui/modals.rs",
        "src/gui/stickers.rs",
        "src/gui/workspace.rs",
        "src/app_core/model/message_actions.rs",
        "src/app_core/model/thread_scripts.rs",
    ] {
        let s = src(p);
        for v in SENDS {
            let pat = format!("WorkerCmd::{v} {{");
            for (i, _) in s.match_indices(&pat) {
                let tail: String = s[i + pat.len()..].chars().take(160).collect();
                assert!(tail.trim_start().starts_with("origin"), "{p}: {v} site without origin: {tail}");
                sites += 1;
            }
        }
    }
    let stickers = src("src/app_core/model/stickers.rs");
    assert!(stickers.contains("WorkerCmd::SendSticker {\n        origin,"));
    // Scripts run by hand and by a message send at one place, which had three.
    // The corner popup sends through `send_text`, checked below.
    assert!(sites >= 11, "GUI send sites found: {sites}");
    let sending = src("src/app_core/model/sending.rs");
    assert!(sending.contains("None => WorkerCmd::SendMessage { origin, client_id"));
    assert!(sending.contains("let command = message.command(origin);"));
    let popup = src("src/app_core/model/corner_popup.rs");
    assert!(popup.contains("self.send_text(message, echo, origin);"));
    for (view, stamp) in [("src/gui/modals.rs", "let origin = self.stamp();"), ("src/gpui_ui/views/corner_popup.rs", "let origin = self.stamp();")] {
        let view = src(view);
        let (before, _) = view.split_once(".send_quick_reply(").expect("the popup sends");
        assert!(before.trim_end().ends_with(&format!("{stamp}\n        self.data")) || before.trim_end().ends_with(&format!("{stamp}\n                self.acct.thread_data")));
    }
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
    let gui = src("src/gui.rs");
    assert!(gui.contains("GuiEvent::MessageScriptsDue { uin, epoch, pending } => {"));
    for v in ["ScreenshotCaptured", "LinkPreviewReady"] {
        assert!(gui.contains(&format!("GuiEvent::{v} {{ ref origin, .. }} if !crate::account_bind::result_applies(")), "{v}");
    }
    assert!(gui.contains("let unsent = sending::Unsent { origin, client_id: client_message_id, thread_id, text };"), "text goes back to its own thread");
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
    assert_eq!(worker.matches("stale_send_failure(&origin, ").count(), 3, "text (before and after the preview wait) and quote settle their echo");
    let sched = between(&worker, "let mut settled = Vec::new();", "let origin = crate::account_manager::active_stamp();");
    assert!(sched.contains("GuiEvent::ScheduledListUpdated"));
    let api = src("src/api_mcp.rs");
    for arm in ["\"zalo_send_message\" => {\n", "\"zalo_send_file\" => {\n"] {
        let body = between(&api, arm, "session.lock().await");
        assert!(body.contains("let requested = crate::account_manager::active_stamp();"), "{arm}");
    }
    let gui = src("src/gui.rs");
    let r = between(&gui, "fn show_recovered_draft(", "\n    }\n");
    assert!(r.contains("self.write_draft(DraftWrite::Save(row));"));
    for p in ["src/gui/workspace.rs", "src/gui/messages.rs", "src/gui/modals.rs"] {
        let s = src(p);
        assert!(!s.contains("WorkerCmd::TriggerScreenshot)") && !s.contains("WorkerCmd::ParseLinkPreview { url"), "{p}");
    }
}

#[test]
fn round_three_fixes() {
    let worker = src("src/app_core/worker.rs");
    let ok = between(&worker, "let _ = gui_tx.send(GuiEvent::AccountSwitched {", "WorkerCmd::WipeLocalData");
    assert!(!ok.contains("finish_switch("), "the worker keeps the flag up after a successful switch");
    let gui = src("src/gui.rs");
    let applied = between(&gui, "GuiEvent::AccountSwitched {\n                uin,", "let switch_now = crate::login::unix_now();");
    assert!(applied.contains("crate::account_bind::finish_switch(seq);"), "the GUI lowers it once applied");
    // A stale event ends its own switch; finish_switch keeps the flag up while a newer one is queued.
    assert!(between(applied, "if epoch < self.active_account_epoch", "return EventFlow::Next;").contains("finish_switch(seq)"), "a stale event ends only its own switch");
    assert!(gui.contains("GuiEvent::SendProgress { ref origin, .. } if !crate::account_bind::result_applies("));
    assert!(!worker.contains("GuiEvent::StatusUpdate(format!(\n                                        \"⏳ Đang tải lên"));
    assert!(worker.contains("unmarked.push((origin.clone(), db_path.clone(), item.id,"));
    assert!(worker.contains("GuiEvent::ScheduledListUpdated { origin });"), "a retry reports with its own stamp");
    let df = between(&worker, "fn dropped_send_failure(cmd: &WorkerCmd)", "\n}\n");
    assert!(df.contains("client_id.unwrap_or_else(crate::chat::next_client_message_id)"), "sends without echo still return their text");
    let failed = between(&gui, "GuiEvent::AccountSwitchFailed { message, current } => {", "self.login.switch_failed();");
    assert!(failed.contains("self.acct.composer.loading_link_previews.clear();"));
}
