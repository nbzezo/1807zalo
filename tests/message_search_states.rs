//! U4: global message search keeps the message id and tells "searching", "no result" and
//! "could not read history" apart.

use zalo_rust::message_search::{append_db_hits, DbHit, MessageSearch, SearchState};

fn hit(thread_id: &str, msg_id: &str, text: &str) -> DbHit {
    DbHit { thread_id: thread_id.into(), msg_id: msg_id.into(), text: text.into(), ts: 1_700_000_000_000 }
}

#[test]
fn the_same_text_in_two_threads_is_two_hits() {
    let mut hits: Vec<(String, String, String)> = vec![("100".into(), "m1".into(), "Đã nhận".into())];
    let db = [hit("100", "m1", "Đã nhận"), hit("200", "m2", "Đã nhận"), hit("100", "m3", "Đã nhận")];
    append_db_hits(&mut hits, &db, |(t, m, x)| (t.as_str(), m.as_str(), x.as_str()), |h| {
        Some((h.thread_id.clone(), h.msg_id.clone(), h.text.clone()))
    });
    let ids: Vec<&str> = hits.iter().map(|(_, m, _)| m.as_str()).collect();
    assert_eq!(ids, ["m1", "m2", "m3"], "only the same message is skipped");
}

#[test]
fn a_hit_without_id_falls_back_to_thread_and_text() {
    let mut hits: Vec<(String, String, String)> = vec![("100".into(), String::new(), "chào".into())];
    let db = [hit("100", "m9", "chào"), hit("200", "m8", "chào")];
    append_db_hits(&mut hits, &db, |(t, m, x)| (t.as_str(), m.as_str(), x.as_str()), |h| {
        Some((h.thread_id.clone(), h.msg_id.clone(), h.text.clone()))
    });
    let ids: Vec<&str> = hits.iter().map(|(_, m, _)| m.as_str()).collect();
    assert_eq!(ids, ["", "m8"]);
}

#[test]
fn search_has_three_outcomes() {
    let mut s = MessageSearch::default();
    assert_eq!(s.state(), SearchState::Idle);
    s.settle("chào", 0.0);
    assert_eq!(s.state(), SearchState::Pending);
    assert!(s.accept("chào".into(), Vec::new()));
    assert_eq!(s.state(), SearchState::Ready, "no hit is a result, not a wait");

    s.settle("chào b", 1.0);
    assert_eq!(s.state(), SearchState::Pending);
    let before = s.version();
    assert!(!s.fail("chào".into()), "a failure for an old query is dropped");
    assert_eq!(s.state(), SearchState::Pending);
    assert!(s.fail("chào b".into()));
    assert_eq!(s.state(), SearchState::Failed);
    assert_ne!(s.version(), before, "the cached list rebuilds");
    assert!(s.db_hits().is_empty());

    s.settle("chào bạn", 2.0);
    assert_eq!(s.state(), SearchState::Pending, "a new query is not failed");
    s.settle("", 3.0);
    assert_eq!(s.state(), SearchState::Idle);
}

#[test]
fn the_gui_keeps_ids_and_states() {
    let gui = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui.rs")).unwrap_or_default().replace("\r\n", "\n");
    let ws = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui/workspace.rs")).unwrap_or_default().replace("\r\n", "\n");
    let search = include_str!("../src/message_search.rs");
    assert!(gui.contains("message_search::search_store(") && search.contains("msg_id: m.msg_id"), "the SQLite hit keeps its id");
    assert!(gui.contains("self.acct.thread_data.message_search.fail(query)"), "a read error is shown, not hidden as no result");
    assert!(ws.contains("self.open_message(&hit_tid, hit_msg_id"), "a click opens that message");
    assert!(ws.contains("SearchState::Pending") && ws.contains("SearchState::Failed"));
}
