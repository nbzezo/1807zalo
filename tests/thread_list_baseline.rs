//! P6 measurements (ignored by default): the work the conversation list redoes when its cache
//! misses (filter + "pinned, then newest" sort whose key scans every message in RAM), the
//! fingerprint checked every frame, and a linear lookup of a conversation by id.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::clock::normalize_ts_ms;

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

fn inbox(threads: usize, per_thread: usize, busy: usize) -> Vec<Thread> {
    (0..threads)
        .map(|k| Thread {
            id: format!("{}", 1_000_000 + k),
            name: format!("Hội thoại {k}"),
            is_group: k % 4 == 0,
            preview: "xem trước".into(),
            messages: (0..if k == 0 { busy } else { per_thread })
                .map(|i| ChatMessage {
                    id: format!("{}", 7_000_000_000u64 + i as u64),
                    text: format!("Tin {i}"),
                    ts: 1_700_000_000_000 + (k * 7 + i) as i64,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
        .collect()
}

/// The cache-miss path of the list, minus the per-thread settings lookups: visible filter,
/// then sort by (pinned, newest message) with the key scanning every message.
fn rebuild(threads: &[Thread], pinned: &[String]) -> Vec<usize> {
    let filtered: Vec<usize> = threads
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.messages.is_empty() || !t.preview.trim().is_empty())
        .map(|(i, _)| i)
        .collect();
    let mut keyed: Vec<(usize, bool, i64)> = filtered
        .iter()
        .map(|&i| {
            let t = &threads[i];
            let last_ts = t.messages.iter().map(|m| normalize_ts_ms(m.ts)).max().unwrap_or(0);
            (i, pinned.contains(&t.id), last_ts)
        })
        .collect();
    keyed.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
    keyed.into_iter().map(|(i, _, _)| i).collect()
}

fn fingerprint(threads: &[Thread]) -> u64 {
    let mut h = DefaultHasher::new();
    threads.len().hash(&mut h);
    threads.iter().take(64).for_each(|t| {
        t.id.hash(&mut h);
        t.preview.hash(&mut h);
        t.messages.len().hash(&mut h);
    });
    h.finish()
}

#[test]
#[ignore = "Run explicitly to print the P6 measurements"]
fn thread_list_rebuild_and_lookup_cost() {
    let pinned: Vec<String> = (0..10).map(|k| format!("{}", 1_000_000 + k * 3)).collect();
    for (threads, per_thread, busy) in [(200, 50, 2_000), (2_000, 20, 10_000), (2_000, 100, 10_000)] {
        let list = inbox(threads, per_thread, busy);
        let total: usize = list.iter().map(|t| t.messages.len()).sum();
        let rebuild_us = median_us(|| {
            std::hint::black_box(rebuild(&list, &pinned));
        });
        let fp_us = median_us(|| {
            std::hint::black_box(fingerprint(&list));
        });
        let last = list[threads - 1].id.clone();
        let find_us = median_us(|| {
            for _ in 0..100 {
                std::hint::black_box(list.iter().position(|t| t.id == last));
            }
        });
        eprintln!(
            "list[threads={threads},messages={total}] rebuild_us={rebuild_us} fingerprint_us={fp_us} find_last_x100_us={find_us}"
        );
    }
}
