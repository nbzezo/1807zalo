//! P10 measurement (ignored by default): the persist writer's cost for a run of one-message
//! batches on an account with many conversations. "every batch" flushes the list after each
//! batch (the behavior before P10); "coalesced" stages it and writes once at the end.
//!
//! cargo test --release --locked --test p10_thread_list_bench -- --ignored --nocapture

use std::time::Instant;

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::persist_queue::{flush_thread_list, write_from, PersistBatch, SummaryCache};

const UIN: &str = "123456789";

fn thread(id: usize, msg: usize) -> Thread {
    Thread {
        id: format!("{}", 1_000_000 + id),
        name: format!("Hội thoại số {id} với một cái tên khá dài"),
        preview: "Một bản xem trước tin nhắn có độ dài vừa phải để giống thật".into(),
        avatar: Some(format!("https://example.invalid/avatar/{id}.jpg")),
        messages: vec![ChatMessage {
            id: format!("{}", 9_000_000_000u64 + msg as u64),
            sender: "5550001".into(),
            text: format!("tin {msg}"),
            ts: 1_700_000_000_000 + msg as i64,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn run(threads: usize, batches: usize, flush_each: bool) -> (f64, u64) {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_current_dir(dir.path()).unwrap();
    zalo_rust::account_manager::set_active_uin(UIN);
    let epoch = zalo_rust::account_manager::account_epoch();
    let mut cache = SummaryCache::default();
    let all: Vec<Thread> = (0..threads).map(|i| thread(i, i)).collect();
    let order: Vec<String> = all.iter().map(|t| t.id.clone()).collect();
    let mut slot = Some(PersistBatch::full(UIN.into(), epoch, all));
    write_from(&mut slot, &mut cache).unwrap();
    flush_thread_list();
    let start = Instant::now();
    for b in 0..batches {
        let one = thread(b % 10, threads + b);
        let mut slot = Some(PersistBatch::changed(UIN.into(), epoch, vec![one], order.clone()));
        write_from(&mut slot, &mut cache).unwrap();
        if flush_each {
            flush_thread_list();
        }
    }
    flush_thread_list();
    let per_batch = start.elapsed().as_secs_f64() * 1000.0 / batches as f64;
    let bytes = std::fs::metadata(zalo_rust::account_manager::threads_snapshot_path(UIN)).map_or(0, |m| m.len());
    (per_batch, bytes)
}

#[test]
#[ignore = "measurement"]
fn thread_list_write_cost_per_batch() {
    for threads in [200usize, 2_000] {
        let batches = 100;
        let (every, bytes) = run(threads, batches, true);
        let (coalesced, _) = run(threads, batches, false);
        println!(
            "threads={threads} file_bytes={bytes} batches={batches} every_batch_ms={every:.3} coalesced_ms={coalesced:.3}"
        );
    }
}
