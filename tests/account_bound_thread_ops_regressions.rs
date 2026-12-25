//! Part 4 of the account-bound side-effects fix: thread, friend and phone-sync commands carry
//! the account they belong to. Source scans only (no network).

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

const CMDS: [&str; 16] = [
    "SendTyping", "SendSeen", "SyncPhoneMessages", "ResendPhoneSyncRequest", "ConfirmSyncMsg",
    "SetThreadVanish", "PinThread", "MarkThreadUnread", "MuteThread", "HideThread", "DeleteThread",
    "AddFriend", "AcceptFriend", "RejectFriend", "UndoFriend", "CheckFriendStatus",
];
const RECHECKED: [&str; 14] = [
    "send typing", "send seen", "sync phone messages", "confirm sync msg", "pin thread",
    "mark thread unread", "mute thread", "hide thread", "delete thread", "add friend",
    "accept friend", "reject friend", "undo friend", "check friend status",
];

#[test]
fn every_thread_op_carries_its_account_and_is_gated() {
    let worker = src("src/app_core/worker.rs");
    let gate = between(&worker, "fn send_origin(cmd: &WorkerCmd)", "\n}\n");
    for v in CMDS {
        let def = between(&worker, &format!("\n    {v} {{\n"), "}");
        assert!(def.contains("origin: crate::account_manager::AccountStamp,"), "{v}");
        assert!(gate.contains(&format!("WorkerCmd::{v} {{ origin, .. }}")), "{v} gated at dequeue");
    }
    for label in RECHECKED {
        assert!(worker.contains(&format!("stale_origin(&s, &origin, \"{label}\")")), "{label}");
    }
}

#[test]
fn dropped_user_actions_say_so() {
    let worker = src("src/app_core/worker.rs");
    let df = between(&worker, "fn dropped_send_failure(cmd: &WorkerCmd)", "\n}\n");
    assert!(df.contains("Thao tác chưa được thực hiện vì tài khoản đã đổi."));
    for v in ["PinThread", "MuteThread", "AddFriend", "SetThreadVanish"] {
        assert!(df.contains(&format!("WorkerCmd::{v} {{ origin, .. }}")), "{v}");
    }
    // T10a: a dropped server delete is reported as a delete failure (the local data is gone).
    let delete = between(df, "WorkerCmd::DeleteThread { origin, op_id, thread_id, .. } => {", "_ => return None,");
    assert!(delete.contains("GuiEvent::ThreadServerDeleteFailed {"), "DeleteThread");
}

#[test]
fn every_producer_stamps_thread_ops() {
    let mut sites = 0;
    for p in ["src/gui.rs", "src/gui/workspace.rs", "src/gui/modals.rs", "src/gui/messages.rs", "src/app_core/worker.rs"] {
        let s = src(p);
        for v in CMDS {
            let pat = format!("WorkerCmd::{v} {{");
            for (i, _) in s.match_indices(&pat) {
                let line_start = s[..i].rfind('\n').map_or(0, |n| n + 1);
                let prefix = &s[line_start..i];
                let tail: String = s[i + pat.len()..].chars().take(200).collect();
                if p.ends_with("worker.rs") && (prefix.trim().is_empty() && tail.trim_start().starts_with("origin,") || prefix.trim().is_empty() && tail.starts_with(" origin,")) {
                    continue;
                }
                assert!(tail.trim_start().starts_with("origin"), "{p}: {v} without origin: {tail}");
                sites += 1;
            }
        }
    }
    assert!(sites >= 16, "thread op sites found: {sites}");
}

#[test]
fn thread_op_results_are_stamped_and_filtered() {
    let gui = src("src/gui.rs");
    let events = src("src/app_core/events.rs");
    let def = between(&events, "pub enum GuiEvent {", "\n}\n");
    for v in ["VanishSettingChanged", "FriendStatusChecked"] {
        let body = between(def, &format!("\n    {v} {{"), "}");
        assert!(body.contains("origin: crate::account_manager::AccountStamp,"), "{v}");
        assert!(gui.contains(&format!("GuiEvent::{v} {{ ref origin, .. }} if !crate::account_bind::result_applies(")), "{v} filtered");
    }
    let worker = src("src/app_core/worker.rs");
    let vanish = between(&worker, "WorkerCmd::SetThreadVanish {\n", "spawn_blocking");
    assert!(vanish.contains("db_path_for_account(&origin.uin)"), "vanish is written to the issuing account");
    let resend = between(&worker, "WorkerCmd::ResendPhoneSyncRequest { origin, threads } => {", "tokio::spawn");
    assert!(resend.contains("let origin_uin = origin.uin;"));
}

#[test]
fn round_one_fixes() {
    let worker = src("src/app_core/worker.rs");
    assert!(!worker.contains("WorkerCmd::SyncPhoneMessages {\n                            origin: crate::account_manager::active_stamp(),"));
    assert!(worker.contains("if let (Some(wtx), true) = (WORKER_TX.get(), origin.uin == uin) {"), "a sync for another account is not queued");
    assert_eq!(worker.matches("origin: crate::account_manager::AccountStamp::new(uin.clone(), login_epoch),").count(), 2);
    assert_eq!(worker.matches("origin: crate::account_manager::AccountStamp::new(origin_uin.clone(), origin_epoch),").count(), 2);
    for lab in ["pin thread", "mark thread unread", "mute thread", "hide thread", "add friend", "accept friend", "reject friend", "undo friend", "confirm sync msg"] {
        let late = between(&worker, &format!("stale_origin(&s, &origin, \"{lab}\") {{"), "return;");
        assert!(late.contains("Thao tác chưa được thực hiện vì tài khoản đã đổi."), "{lab} says so");
    }
    // T10a: a late-rejected server delete is reported as a delete failure.
    let late_delete = between(&worker, "stale_origin(&s, &origin, \"delete thread\") {", "return;");
    assert!(late_delete.contains("GuiEvent::ThreadServerDeleteFailed {"), "delete thread says so");
}

#[test]
fn round_two_fixes() {
    let worker = src("src/app_core/worker.rs");
    let arm = between(&worker, "WorkerCmd::SyncPhoneMessages {\n                            origin,", "let sync_uin = s");
    assert!(arm.contains("let origin_epoch = origin.epoch;") && arm.contains("let origin_uin = origin.uin.clone();"));
    let late = between(arm, "stale_origin(&s, &origin, \"sync phone messages\")", "return;");
    assert!(late.contains("GuiEvent::PhoneSyncFinished {") && late.contains("cancelled: true,"), "a refused sync ends the pending state");
}
