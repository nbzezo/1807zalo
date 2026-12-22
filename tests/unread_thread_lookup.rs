//! `MessageStore::unread_thread` answers for one thread exactly what `list_unread_threads` says
//! about it (Đợt 4, L1b), without listing the other threads.

use zalo_rust::store::{MessageStore, StoredMessage, StoredThread};

fn seed(store: &mut MessageStore) {
    let threads = [("a", "100"), ("b", "200"), ("c", ""), ("d", "out_1"), ("e", "300")];
    for (tid, read) in threads {
        store
            .upsert_thread(&StoredThread {
                thread_id: tid.into(),
                name: format!("Hội thoại {tid}"),
                last_read_msg_id: read.into(),
                ..Default::default()
            })
            .unwrap();
    }
    let rows: [(&str, &str, i64, bool, &str); 10] = [
        ("a", "101", 5, false, "a1"),
        ("a", "102", 9, false, "a2"),
        ("a", "103", 11, true, "a đi"),
        ("a", "99", 1, false, "a cũ"),
        ("b", "150", 3, false, "b đã đọc"),
        ("c", "500", 4, false, "c không có mốc"),
        ("d", "600", 6, false, "d mốc lạ"),
        ("e", "1000", 7, false, "e dài hơn"),
        ("e", "out_9", 8, false, "e không phải số"),
        ("e", "250", 2, false, "e đã đọc"),
    ];
    for (tid, id, ts, out, text) in rows {
        store
            .upsert_message(&StoredMessage {
                msg_id: id.into(),
                thread_id: tid.into(),
                sender_id: "s".into(),
                sender_name: "Lan".into(),
                text: text.into(),
                msg_type: "webchat".into(),
                ts,
                is_outgoing: out,
                raw_json: "{}".into(),
            })
            .unwrap();
    }
}

#[test]
fn unread_thread_matches_the_list_entry_for_every_thread() {
    let mut store = MessageStore::open(":memory:").unwrap();
    seed(&mut store);
    let listed = store.list_unread_threads(500).unwrap();
    let ids: Vec<&str> = listed.iter().map(|t| t.thread_id.as_str()).collect();
    assert_eq!(ids, ["a", "e"]);
    for tid in ["a", "b", "c", "d", "e", "missing"] {
        let one = store.unread_thread(tid).unwrap();
        let expected = listed.iter().find(|t| t.thread_id == tid).cloned();
        assert_eq!(one, expected, "{tid}");
    }
    let a = store.unread_thread("a").unwrap().unwrap();
    assert_eq!((a.unread_count, a.latest_ts, a.latest_text.as_str()), (2, 9, "a2"));
}
