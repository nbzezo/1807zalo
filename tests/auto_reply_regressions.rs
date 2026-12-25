//! E6 (A7): auto-reply answers a message once, only new messages, with a per-conversation
//! cooldown and a per-minute cap, from one hook shared by socket and HTTP poll, with rules
//! per account. No network; temp files only.

use serde_json::json;
use zalo_rust::api_mcp::AutoReplyRule;
use zalo_rust::auto_reply::{
    load_rules_at, save_rules_at, Incoming, ReplyGate, HISTORY_GRACE_MS, MAX_REPLIES_PER_MINUTE,
    THREAD_COOLDOWN_MS,
};
use zalo_rust::chat::{ChatMessage, Thread};

fn rule(keyword: &str, reply: &str) -> AutoReplyRule {
    AutoReplyRule {
        id: "r1".into(),
        keyword: keyword.into(),
        match_mode: "contains".into(),
        reply_text: reply.into(),
        enabled: true,
        scope: "all".into(),
    }
}

fn msg<'a>(id: &'a str, ts_ms: i64, text: &'a str) -> Incoming<'a> {
    Incoming { msg_id: id, ts_ms, text, is_outgoing: false }
}

const NOW: i64 = 1_800_000_000_000;

#[test]
fn the_same_message_is_answered_once_across_polls_and_the_socket() {
    let rules = [rule("giá", "Shop sẽ báo giá sớm.")];
    let mut gate = ReplyGate::default();
    let m = msg("m1", NOW, "cho hỏi giá");
    assert_eq!(gate.decide("A", "t1", false, m, &rules, NOW).as_deref(), Some("Shop sẽ báo giá sớm."));
    for later in [NOW + 5_000, NOW + 120_000, NOW + 3_600_000] {
        assert_eq!(gate.decide("A", "t1", false, m, &rules, later), None, "poll again at {later}");
    }
    assert!(
        gate.decide("B", "t1", false, m, &rules, NOW).is_some(),
        "another account seeing the same id is its own decision"
    );
}

#[test]
fn history_from_before_the_account_was_seen_gets_no_reply() {
    let rules = [rule("giá", "Báo giá")];
    let mut gate = ReplyGate::default();
    let old = msg("old", NOW - HISTORY_GRACE_MS - 1, "giá?");
    assert_eq!(gate.decide("A", "t1", false, old, &rules, NOW), None);
    let new = msg("new", NOW + 1_000, "giá?");
    assert!(gate.decide("A", "t1", false, new, &rules, NOW + 1_000).is_some());
}

/// Two bots answering each other every 2 s stay inside one cooldown window for 30 messages.
const _: () = assert!(29 * 2_000 < THREAD_COOLDOWN_MS);

#[test]
fn two_auto_repliers_cannot_ping_pong() {
    let rules = [rule("xin chào", "Xin chào! Tôi sẽ trả lời sau.")];
    let mut gate = ReplyGate::default();
    let mut replies = 0;
    for i in 0..30i64 {
        let at = NOW + i * 2_000;
        let id = format!("bot{i}");
        let m = msg(&id, at, "Xin chào! Tôi là trợ lý tự động.");
        if gate.decide("A", "t1", false, m, &rules, at).is_some() {
            replies += 1;
        }
    }
    assert_eq!(replies, 1, "one reply per cooldown, not one per bot message");
    let mirror = msg("echo", NOW + 200_000, "Xin chào! Tôi sẽ trả lời sau.");
    assert_eq!(gate.decide("A", "t2", false, mirror, &rules, NOW + 200_000), None, "an echo of our own reply is not answered");
}

#[test]
fn an_account_never_exceeds_the_per_minute_cap() {
    let rules = [rule("hi", "hello")];
    let mut gate = ReplyGate::default();
    let mut sent = 0;
    for i in 0..20 {
        let id = format!("m{i}");
        let thread = format!("t{i}");
        if gate.decide("A", &thread, false, msg(&id, NOW, "hi"), &rules, NOW + i).is_some() {
            sent += 1;
        }
    }
    assert_eq!(sent, MAX_REPLIES_PER_MINUTE);
    assert!(gate.decide("A", "t99", false, msg("late", NOW + 61_000, "hi"), &rules, NOW + 61_000).is_some(), "the window slides");
}

#[test]
fn outgoing_and_unmatched_messages_get_nothing() {
    let rules = [rule("giá", "Báo giá")];
    let mut gate = ReplyGate::default();
    let mine = Incoming { msg_id: "x", ts_ms: NOW, text: "giá", is_outgoing: true };
    assert_eq!(gate.decide("A", "t", false, mine, &rules, NOW), None);
    assert_eq!(gate.decide("A", "t", false, msg("y", NOW, "chào"), &rules, NOW), None);
    assert_eq!(gate.decide("A", "t", false, msg("", NOW, "giá"), &rules, NOW), None);
}

#[test]
fn history_does_not_fill_the_dedupe_set_and_evict_an_answered_message() {
    let rules = [rule("giá", "Báo giá")];
    let mut gate = ReplyGate::default();
    let answered = msg("answered", NOW, "giá?");
    assert!(gate.decide("A", "t1", false, answered, &rules, NOW).is_some());
    for i in 0..5_000 {
        let id = format!("hist{i}");
        let old = msg(&id, NOW - HISTORY_GRACE_MS - 1 - i, "giá?");
        assert_eq!(gate.decide("A", "t2", false, old, &rules, NOW + 1), None);
    }
    let later = NOW + THREAD_COOLDOWN_MS * 3;
    assert_eq!(
        gate.decide("A", "t1", false, answered, &rules, later),
        None,
        "history must not push the answered id out and let it be answered again"
    );
}

/// Messages as the real parser builds them from a payload (`merge_previews`).
fn parsed(payload: serde_json::Value) -> Vec<(Thread, ChatMessage)> {
    let mut threads = vec![Thread { id: "contact-1".into(), ..Default::default() }];
    zalo_rust::chat::merge_previews(&mut threads, &json!({"error_code":0,"data":[{"messages":[payload]}]}));
    threads
        .into_iter()
        .flat_map(|t| t.messages.clone().into_iter().map(move |m| (t.clone(), m)))
        .collect()
}

fn one(payload: serde_json::Value) -> (Thread, ChatMessage) {
    let mut all = parsed(payload);
    assert_eq!(all.len(), 1, "one parsed message");
    all.remove(0)
}

#[test]
fn the_socket_and_http_copies_of_one_message_share_one_key() {
    let rules = [rule("giá", "Báo giá")];
    let socket = one(json!({
        "globalMsgId": "9001", "cliMsgId": "5001", "idTo": "me", "uidFrom": "contact-1",
        "ts": NOW, "content": "giá?"
    }));
    let http = one(json!({
        "msgId": "9001", "idTo": "me", "uidFrom": "contact-1", "ts": NOW, "content": "giá?"
    }));
    assert_eq!(zalo_rust::auto_reply::server_key(&socket.1).as_deref(), Some("9001"));
    assert_eq!(zalo_rust::auto_reply::server_key(&http.1).as_deref(), Some("9001"));
    let mut gate = ReplyGate::default();
    assert!(gate.decide_message("A", &socket.0, &socket.1, &rules, NOW).is_some());
    let after_cooldown = NOW + THREAD_COOLDOWN_MS * 2;
    assert_eq!(
        gate.decide_message("A", &http.0, &http.1, &rules, after_cooldown),
        None,
        "the HTTP copy of an answered socket message is not answered again"
    );
}

#[test]
fn distinct_server_messages_sharing_a_client_id_are_not_merged() {
    let rules = [rule("giá", "Báo giá")];
    let a = one(json!({
        "globalMsgId": "9001", "cliMsgId": "5001", "idTo": "me", "uidFrom": "contact-1",
        "ts": NOW, "content": "giá?"
    }));
    let b = one(json!({
        "globalMsgId": "9002", "cliMsgId": "5001", "idTo": "me", "uidFrom": "contact-1",
        "ts": NOW, "content": "giá?"
    }));
    let mut gate = ReplyGate::default();
    assert!(gate.decide_message("A", &a.0, &a.1, &rules, NOW).is_some());
    let after_cooldown = NOW + THREAD_COOLDOWN_MS * 2;
    assert!(gate.decide_message("A", &b.0, &b.1, &rules, after_cooldown).is_some());
}

#[test]
fn a_message_without_a_server_id_gets_no_reply() {
    let rules = [rule("giá", "Báo giá")];
    let (t, m) = one(json!({"cliMsgId": "5001", "idTo": "me", "uidFrom": "contact-1", "ts": NOW, "content": "giá?"}));
    assert_eq!(zalo_rust::auto_reply::server_key(&m), None);
    assert_eq!(ReplyGate::default().decide_message("A", &t, &m, &rules, NOW), None);
}

fn timed(id: &str, ts: i64) -> (Thread, ChatMessage) {
    let t = Thread { id: "contact-1".into(), ..Default::default() };
    let m = ChatMessage { id: id.into(), ts, text: "giá?".into(), ..Default::default() };
    (t, m)
}

#[test]
fn timestamps_in_seconds_or_milliseconds_are_compared_alike() {
    let rules = [rule("giá", "Báo giá")];
    let (t, secs) = timed("s1", NOW / 1000);
    assert!(ReplyGate::default().decide_message("A", &t, &secs, &rules, NOW).is_some(), "seconds are new, not history");
    let (t, millis) = timed("m1", NOW);
    assert!(ReplyGate::default().decide_message("A", &t, &millis, &rules, NOW).is_some());
    let (t, edge) = timed("e1", NOW - HISTORY_GRACE_MS);
    assert!(ReplyGate::default().decide_message("A", &t, &edge, &rules, NOW).is_some(), "the grace boundary is new");
    let (t, past) = timed("p1", (NOW - HISTORY_GRACE_MS - 1_000) / 1000);
    assert_eq!(ReplyGate::default().decide_message("A", &t, &past, &rules, NOW), None, "old seconds are history");
    let (t, missing) = timed("z1", 0);
    assert_eq!(ReplyGate::default().decide_message("A", &t, &missing, &rules, NOW), None, "no time: treated as history");
}

#[test]
fn rules_belong_to_one_account() {
    let a = zalo_rust::auto_reply::rules_path_for("100000001");
    let b = zalo_rust::auto_reply::rules_path_for("100000002");
    assert_ne!(a, b);
    assert!(a.ends_with("autoreply_rules.json") && a.to_string_lossy().contains("100000001"));
    assert_eq!(
        zalo_rust::auto_reply::rules_path_for(""),
        std::path::PathBuf::from("autoreply_rules.json"),
        "no account: the old shared file"
    );
}

struct Files {
    _dir: tempfile::TempDir,
    legacy: std::path::PathBuf,
    account: std::path::PathBuf,
}

fn files_with_legacy() -> Files {
    let dir = tempfile::tempdir().expect("tempdir");
    let legacy = dir.path().join("autoreply_rules.json");
    let account = dir.path().join("accounts").join("100000001").join("autoreply_rules.json");
    save_rules_at(&legacy, &[rule("giá", "Báo giá chung")]).expect("legacy");
    Files { _dir: dir, legacy, account }
}

#[test]
fn a_missing_account_file_starts_from_a_copy_of_the_shared_rules() {
    let f = files_with_legacy();
    let rules = load_rules_at(&f.account, &f.legacy);
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].reply_text, "Báo giá chung");
    assert!(f.account.exists(), "copied as the account's own");
    let parent = f.account.parent().expect("parent");
    let leftovers = std::fs::read_dir(parent).expect("dir").count();
    assert_eq!(leftovers, 1, "no staging file left behind");
}

#[test]
fn an_existing_account_file_wins_over_the_shared_rules() {
    let f = files_with_legacy();
    save_rules_at(&f.account, &[]).expect("own");
    assert!(load_rules_at(&f.account, &f.legacy).is_empty(), "an empty own list stays empty");
}

#[test]
fn a_broken_account_file_is_neither_replaced_nor_migrated_over() {
    let f = files_with_legacy();
    std::fs::create_dir_all(f.account.parent().expect("parent")).expect("dir");
    std::fs::write(&f.account, b"{ not json").expect("write");
    assert!(load_rules_at(&f.account, &f.legacy).is_empty(), "fail closed: no auto-reply");
    assert_eq!(std::fs::read(&f.account).expect("read"), b"{ not json", "left as it was");
}

#[test]
fn an_unreadable_account_file_is_not_migrated_over() {
    let f = files_with_legacy();
    std::fs::create_dir_all(&f.account).expect("a directory where the file should be");
    assert!(load_rules_at(&f.account, &f.legacy).is_empty());
    assert!(f.account.is_dir(), "left as it was");
}

#[test]
fn incoming_has_no_debug_that_could_print_message_text() {
    let s = src("src/auto_reply.rs");
    assert!(s.contains("#[derive(Clone, Copy)]\npub struct Incoming<'a>"));
    assert!(!s.contains("impl std::fmt::Debug for Incoming") && !s.contains("impl Debug for Incoming"));
}

fn src(path: &str) -> String {
    std::fs::read_to_string(path).expect("source").replace("\r\n", "\n")
}

#[test]
fn socket_and_poll_share_one_hook_that_queues_plain_text_auto_replies() {
    let w = src("src/app_core/worker.rs");
    assert_eq!(w.matches("auto_reply_incoming(\n").count(), 2, "socket and poll");
    assert!(!w.contains("match_autoreply_rule("), "no second matcher in the worker");
    let hook = w
        .split("fn auto_reply_incoming(")
        .nth(1)
        .and_then(|r| r.split("\n}\n").next())
        .expect("hook");
    assert!(hook.contains("gate.decide_message("));
    assert!(hook.contains("crate::auto_reply::load_rules_for(&origin.uin)"), "the account's own rules");
    assert!(hook.contains("WorkerCmd::SendAutoReply {"), "through the auto-reply command");
    assert!(!hook.contains("WorkerCmd::SendMessage"), "not the composer send, which may make a link card");
    let handler = w
        .split("WorkerCmd::SendAutoReply { origin, turn, to_id, text, is_group } => {")
        .nth(1)
        .and_then(|r| r.split("WorkerCmd::SendQuote {").next())
        .expect("handler");
    assert!(handler.contains("send_message_with_client_id(") && handler.contains("send_group_message_with_client_id("));
    assert!(!handler.contains("extract_first_url") && !handler.contains("send_link_message"), "plain text only");
    assert!(!handler.contains("GuiEvent::SendFailed"), "a failure never restores text into a composer or draft");
    let api = src("src/api_mcp.rs");
    assert!(api.contains("crate::auto_reply::load_rules_for(&crate::account_manager::active_uin())"));
    assert!(api.contains("crate::auto_reply::save_rules_for(&crate::account_manager::active_uin(), rules)"));
}
