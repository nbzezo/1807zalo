use zalo_rust::message_search::{append_db_hits, DbHit, MessageSearch, DEBOUNCE_SECS, MAX_HITS};

fn hit(thread_id: &str, text: &str) -> DbHit {
    DbHit {
        thread_id: thread_id.into(),
        msg_id: String::new(),
        text: text.into(),
        ts: 1_700_000_000_000,
    }
}

#[test]
fn search_waits_for_a_pause_in_typing() {
    let mut search = MessageSearch::default();
    assert!(!search.settle("ch", 10.0));
    assert!(!search.settle("chà", 10.1));
    assert!((search.wait_left(10.1) - DEBOUNCE_SECS).abs() < 1e-9);
    assert!(!search.settle("chà", 10.1 + DEBOUNCE_SECS / 2.0));
    assert!(search.settle("chà", 10.1 + DEBOUNCE_SECS));
    assert_eq!(search.wait_left(10.1 + DEBOUNCE_SECS), 0.0);
}

#[test]
fn each_settled_query_is_searched_once() {
    let mut search = MessageSearch::default();
    search.settle("", 0.0);
    assert_eq!(search.take_request(), None, "an empty box searches nothing");
    search.settle("chào", 1.0);
    assert_eq!(search.take_request().as_deref(), Some("chào"));
    assert_eq!(search.take_request(), None);
    search.settle("", 2.0);
    search.settle("chào", 3.0);
    assert_eq!(search.take_request().as_deref(), Some("chào"), "typed again after clearing");
}

#[test]
fn late_results_for_an_old_query_are_dropped() {
    let mut search = MessageSearch::default();
    search.settle("chà", 0.0);
    search.settle("chào", 0.1);
    let before = search.version();
    assert!(!search.accept("chà".into(), vec![hit("100", "chà")]));
    assert!(search.db_hits().is_empty());
    assert_eq!(search.version(), before);

    assert!(search.accept("chào".into(), vec![hit("100", "chào bạn")]));
    assert_eq!(search.db_hits(), [hit("100", "chào bạn")]);
    assert_ne!(search.version(), before);

    search.settle("chào b", 0.5);
    assert!(search.db_hits().is_empty(), "results belong to the query they were made for");
}

#[test]
fn database_hits_follow_memory_hits_without_repeats() {
    let mut hits = vec![("100".to_string(), "chào bạn".to_string())];
    let db = [hit("100", "chào bạn"), hit("200", "chào cả nhà"), hit("999", "ẩn"), hit("300", "chào")];
    append_db_hits(
        &mut hits,
        &db,
        |(thread_id, text)| (thread_id.as_str(), "", text.as_str()),
        |h| (h.thread_id != "999").then(|| (h.thread_id.clone(), h.text.clone())),
    );
    let texts: Vec<&str> = hits.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(texts, ["chào bạn", "chào cả nhà", "chào"]);
}

#[test]
fn database_hits_stop_at_the_limit() {
    let mut hits: Vec<String> = (0..MAX_HITS - 1).map(|n| format!("ram {n}")).collect();
    let db = [hit("1", "db 1"), hit("2", "db 2")];
    append_db_hits(&mut hits, &db, |t| ("", "", t.as_str()), |h| Some(h.text.clone()));
    assert_eq!(hits.len(), MAX_HITS);
    assert_eq!(hits.last().map(String::as_str), Some("db 1"));
}
