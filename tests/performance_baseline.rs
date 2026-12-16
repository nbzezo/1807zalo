use std::time::Instant;
use zalo_rust::store::{MessageStore, StoredMessage};

#[test]
#[ignore = "Run explicitly in release mode to measure the synthetic baseline"]
fn history_and_search_baseline() {
    let started = Instant::now();
    let mut store = MessageStore::open(":memory:").unwrap();
    eprintln!("open_empty_us={}", started.elapsed().as_micros());
    store.conn.execute_batch("BEGIN").unwrap();
    for i in 0..10_000 {
        store
            .upsert_message(&StoredMessage {
                msg_id: i.to_string(),
                thread_id: "benchmark".into(),
                sender_id: "synthetic".into(),
                sender_name: "Test".into(),
                text: format!("Tin nhắn thử nghiệm đường Nguyễn Huệ {i}"),
                msg_type: "webchat".into(),
                ts: i,
                is_outgoing: false,
                raw_json: "{}".into(),
            })
            .unwrap();
    }
    store.conn.execute_batch("COMMIT").unwrap();
    for _ in 0..5 {
        store.messages_for("benchmark", 100).unwrap();
        store.search_messages("duong nguyen", 100).unwrap();
    }
    for run in 0..20 {
        let started = Instant::now();
        assert_eq!(store.messages_for("benchmark", 100).unwrap().len(), 100);
        let history = started.elapsed().as_micros();
        let started = Instant::now();
        assert_eq!(
            store.search_messages("duong nguyen", 100).unwrap().len(),
            100
        );
        eprintln!(
            "run={run},history_us={history},search_us={}",
            started.elapsed().as_micros()
        );
    }
}
