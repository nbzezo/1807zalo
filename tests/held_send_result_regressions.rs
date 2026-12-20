//! F-T10a-3: a send result (confirmation or failure) that arrives while its conversation is held
//! back by a running delete lands on the held copy, so a failed delete brings the conversation
//! back with the message's real state. The held copy is never written to the store meanwhile.
//! Pure helpers plus source scans of the GUI wiring; no network, no store.

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::message_model::DeliveryState;
use zalo_rust::outgoing::{confirm, echo_id, insert_echo, mark_unsent, owner_index, sent_message, FailureOutcome};
use zalo_rust::thread_delete::{fold_incoming, send_owner};

fn thread(id: &str) -> Thread {
    Thread {
        id: id.into(),
        name: id.into(),
        ..Default::default()
    }
}

fn with_echo(id: &str, client_id: &str) -> Thread {
    let mut t = thread(id);
    insert_echo(
        &mut t,
        ChatMessage {
            id: echo_id(client_id),
            client_message_id: client_id.into(),
            sender: "Tôi".into(),
            text: "xin chào".into(),
            is_outgoing: true,
            ts: 1_000,
            ..Default::default()
        },
    );
    t
}

#[test]
fn shown_thread_wins_and_is_not_marked_held() {
    let mut shown = vec![with_echo("a", "c1")];
    let mut held = [with_echo("a", "c1")];
    let (t, is_held) = send_owner(&mut shown, held.iter_mut(), "a", "c1").unwrap();
    assert!(!is_held);
    assert_eq!(t.id, "a");
}

#[test]
fn held_copy_is_found_by_id_then_by_echo() {
    let mut shown = vec![thread("other")];
    let mut held = [thread("x"), with_echo("b", "c2")];
    let (t, is_held) = send_owner(&mut shown, held.iter_mut(), "b", "c2").unwrap();
    assert!(is_held);
    assert_eq!(t.id, "b");
    let (t, is_held) = send_owner(&mut shown, held.iter_mut(), "renamed", "c2").unwrap();
    assert!(is_held, "thread id changed by a merge: found through the echo");
    assert_eq!(t.id, "b");
    assert!(send_owner(&mut shown, held.iter_mut(), "none", "c9").is_none());
}

#[test]
fn owner_index_matches_thread_of_rules() {
    let threads = vec![thread("a"), with_echo("b", "c3")];
    assert_eq!(owner_index(&threads, "a", "zz"), Some(0));
    assert_eq!(owner_index(&threads, "gone", "c3"), Some(1));
    assert_eq!(owner_index(&threads, "gone", "zz"), None);
}

#[test]
fn confirmation_on_held_copy_survives_a_failed_delete() {
    let mut shown: Vec<Thread> = Vec::new();
    let mut held = [with_echo("b", "c4")];
    let (t, is_held) = send_owner(&mut shown, held.iter_mut(), "b", "c4").unwrap();
    assert!(is_held);
    confirm(t, sent_message("c4", "srv_99", "xin chào".into(), None));
    let restored = &held[0];
    assert!(restored.messages.iter().any(|m| m.id == "srv_99"), "server id kept on the held copy");
    assert!(
        !restored.messages.iter().any(|m| m.id == echo_id("c4")),
        "echo replaced, not left as 'being sent'"
    );
    // A later incoming copy folded into the held copy keeps the confirmed message.
    let mut incoming = thread("b");
    incoming.messages.push(ChatMessage {
        id: "srv_100".into(),
        text: "trả lời".into(),
        ts: 5_000,
        ..Default::default()
    });
    fold_incoming(&mut held[0], incoming);
    assert!(held[0].messages.iter().any(|m| m.id == "srv_99"));
    assert!(held[0].messages.iter().any(|m| m.id == "srv_100"));
}

#[test]
fn failure_on_held_copy_marks_the_echo() {
    let mut shown: Vec<Thread> = vec![thread("a")];
    let mut held = [with_echo("b", "c5")];
    let (t, _) = send_owner(&mut shown, held.iter_mut(), "b", "c5").unwrap();
    assert_eq!(mark_unsent(t, "c5", DeliveryState::Failed), FailureOutcome::Marked);
    let echo = held[0].messages.iter().find(|m| m.id == echo_id("c5")).unwrap();
    assert_eq!(echo.delivery, DeliveryState::Failed);
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let a = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let b = s[a + start.len()..]
        .find(end)
        .map(|b| a + start.len() + b)
        .unwrap_or_else(|| panic!("missing {end}"));
    &s[a..b]
}

#[test]
fn gui_send_results_reach_held_copies_and_never_persist_them() {
    let gui = src("src/gui.rs");
    for (start, end) in [
        ("                GuiEvent::MessageSent {\n                    origin: _,", "GuiEvent::StickerSent"),
        ("                GuiEvent::StickerSent {\n                    origin: _,", "GuiEvent::AttachmentSent"),
        ("                GuiEvent::AttachmentSent { origin: _,", "GuiEvent::QuoteSent"),
        ("                GuiEvent::QuoteSent {\n                    origin: _,", "GuiEvent::Reacted"),
    ] {
        let arm = between(&gui, start, end);
        assert!(arm.contains("self.send_result_owner("), "{start}: must look at held copies");
        assert!(!arm.contains("thread_of(&mut self.threads"), "{start}: shown list only");
        assert!(arm.contains("if !held {\n"), "{start}: held copy must not be persisted");
    }
    let failed = between(&gui, "                GuiEvent::SendFailed {\n                    origin,", "GuiEvent::OutboxDraftRecovered");
    assert!(failed.contains("self.send_result_owner("));
    assert!(failed.contains("&& !held"), "no 'other conversation' toast for a conversation being deleted");
    let sent = between(&gui, "                GuiEvent::MessageSent {\n                    origin: _,", "GuiEvent::StickerSent");
    assert!(sent.contains("self.clear_held_sent_draft(&thread_id, &text);"));
    let owner = between(&gui, "    fn send_result_owner(", "\n    }\n");
    assert!(owner.contains("self.pending_thread_deletes.values_mut()"));
}
