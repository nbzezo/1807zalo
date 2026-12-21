//! P2 measurements (ignored by default; run with `--ignored --nocapture`).
//!
//! For one new message in a busy conversation and for a whole-list persist (pin, mute, rename):
//! - `plan_us`: building the batch on the UI thread;
//! - `write_us`: `persist_threads` of that batch into an SQLite store that already holds it;
//! - `sent_msgs`: messages the batch carries to the writer.
//!
//! `old_*` repeats what the GUI did before P2 (copy every message of the threads in scope and
//! write them all); `new_*` goes through `PersistLedger`.

use std::collections::HashSet;
use std::time::Instant;

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::persist_queue::PersistLedger;
use zalo_rust::store::{persist_threads, MessageStore};

const UIN: &str = "123456789";

fn message(id: u64, i: usize) -> ChatMessage {
    ChatMessage {
        id: id.to_string(),
        sender: "5550001".into(),
        text: format!("Tin nhắn {i} nội dung thử nghiệm"),
        ts: 1_700_000_000_000 + i as i64,
        ..Default::default()
    }
}

fn inbox(threads: usize, busy: usize) -> Vec<Thread> {
    (0..threads)
        .map(|k| {
            let count = if k == 0 { busy } else { 20 };
            Thread {
                id: format!("{}", 1_000_000 + k),
                name: format!("Hội thoại {k}"),
                is_group: k % 4 == 0,
                messages: (0..count).map(|i| message(7_000_000_000 + (k * 100_000 + i) as u64, i)).collect(),
                ..Default::default()
            }
        })
        .collect()
}

fn median(mut samples: Vec<u128>) -> u128 {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

#[test]
#[ignore = "Run explicitly to print the P2 measurements"]
fn persist_batch_cost_old_copy_vs_dirty_sets() {
    for (count, busy) in [(200usize, 500usize), (200, 2_000), (2_000, 2_000)] {
        let mut threads = inbox(count, busy);
        let mut ledger = PersistLedger::default();
        let mut store = MessageStore::open(":memory:").unwrap();
        let now = Instant::now();
        let (first, update) = ledger.plan(UIN, 1, &mut threads, None, now).unwrap();
        ledger.commit(update);
        persist_threads(&mut store, &first.threads).unwrap();
        let busy_id = HashSet::from([threads[0].id.clone()]);

        for (label, scope) in [("new_message_busy_thread", Some(&busy_id)), ("whole_list", None)] {
            let (mut old_plan, mut old_write, mut old_sent) = (Vec::new(), Vec::new(), 0usize);
            for _ in 0..15 {
                let next = threads[0].messages.len();
                threads[0].messages.push(message(8_000_000_000 + next as u64, next));
                let started = Instant::now();
                let copy: Vec<Thread> = match scope {
                    Some(ids) => threads.iter().filter(|t| ids.contains(&t.id)).cloned().collect(),
                    None => threads.clone(),
                };
                let order = zalo_rust::persist_queue::list_order(&threads);
                old_plan.push(started.elapsed().as_micros());
                std::hint::black_box(&order);
                old_sent = copy.iter().map(|t| t.messages.len()).sum();
                let started = Instant::now();
                persist_threads(&mut store, &copy).unwrap();
                old_write.push(started.elapsed().as_micros());
            }
            let (mut plan, mut write, mut sent) = (Vec::new(), Vec::new(), 0usize);
            for round in 0..15 {
                let next = threads[0].messages.len();
                threads[0].messages.push(message(8_000_000_000 + next as u64, next));
                let started = Instant::now();
                let (batch, update) = ledger.plan(UIN, 1, &mut threads, scope, now).unwrap();
                ledger.commit(update);
                plan.push(started.elapsed().as_micros());
                sent = batch.threads.iter().map(|t| t.messages.len()).sum();
                let started = Instant::now();
                persist_threads(&mut store, &batch.threads).unwrap();
                write.push(started.elapsed().as_micros());
                let _ = round;
            }
            eprintln!(
                "p2[{label},threads={count},busy_msgs={busy}] old_plan_us={} old_write_us={} old_sent={old_sent} new_plan_us={} new_write_us={} new_sent={sent}",
                median(old_plan),
                median(old_write),
                median(plan),
                median(write)
            );
        }
    }
}
