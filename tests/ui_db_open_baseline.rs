//! P4 measurement (ignored by default): what one UI-thread refresh paid by opening the account
//! database itself (`MessageStore::open` runs the schema checks each time) and reading.

use std::time::Instant;

use zalo_rust::store::{MessageStore, StoredMessage};

fn median_us(mut f: impl FnMut()) -> u128 {
    f();
    let mut samples: Vec<u128> = (0..15)
        .map(|_| {
            let started = Instant::now();
            f();
            started.elapsed().as_micros()
        })
        .collect();
    samples.sort_unstable();
    samples[samples.len() / 2]
}

#[test]
#[ignore = "Run explicitly to print the P4 measurements"]
fn ui_thread_store_open_cost() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("1_history.db").to_string_lossy().into_owned();
    {
        let mut store = MessageStore::open(&path).unwrap();
        store.conn.execute_batch("BEGIN").unwrap();
        for i in 0..20_000u64 {
            store
                .upsert_message(&StoredMessage {
                    msg_id: (7_000_000_000 + i).to_string(),
                    thread_id: format!("t{}", i % 500),
                    sender_id: "s".into(),
                    sender_name: "Người gửi".into(),
                    text: format!("Tin nhắn {i}"),
                    msg_type: "webchat".into(),
                    ts: i as i64,
                    is_outgoing: false,
                    raw_json: "{}".into(),
                })
                .unwrap();
        }
        store.conn.execute_batch("COMMIT").unwrap();
        for i in 0..50u64 {
            store.save_message_item(&(7_000_000_000 + i).to_string(), &format!("t{}", i % 500), 1).unwrap();
            store.set_draft(&format!("t{i}"), "nháp", "", 1).unwrap();
        }
    }
    let open_only = median_us(|| {
        std::hint::black_box(MessageStore::open(&path).unwrap());
    });
    let saved = median_us(|| {
        std::hint::black_box(MessageStore::open(&path).unwrap().list_saved_items());
    });
    let drafts = median_us(|| {
        let st = MessageStore::open(&path).unwrap();
        std::hint::black_box((st.list_draft_threads(), st.list_reminders()));
    });
    let due = median_us(|| {
        std::hint::black_box(MessageStore::open(&path).unwrap().due_saved_items(10));
    });
    // The store writer holds a write transaction (a history batch) while the UI thread opens.
    let writer_path = path.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let store = MessageStore::open(&writer_path).unwrap();
        store.conn.execute_batch("BEGIN IMMEDIATE; UPDATE messages SET text = text || '' WHERE rowid < 50;").unwrap();
        ready_tx.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        store.conn.execute_batch("COMMIT").unwrap();
    });
    ready_rx.recv().unwrap();
    let started = Instant::now();
    let during_write = MessageStore::open(&path).map(|st| st.list_saved_items().len());
    let during_write_us = started.elapsed().as_micros();
    writer.join().unwrap();
    eprintln!("refresh_saved_items_during_300ms_write_us={during_write_us} ok={}", during_write.is_ok());
    eprintln!("open_existing_file_us={open_only}");
    eprintln!("refresh_saved_items_us={saved}");
    eprintln!("refresh_draft_reminder_cache_us={drafts}");
    eprintln!("toast_due_saved_us={due}");
}
