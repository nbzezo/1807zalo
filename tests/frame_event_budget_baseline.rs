//! P5 measurements (ignored by default; run with `--ignored --nocapture`):
//! - the fixed work one `LiveThreadsUpdated` pass does on a 2 000-conversation list, whatever the
//!   number of messages it carries (rebuilt from the same library calls `check_events` makes);
//! - `list_saved_accounts`, which the login screen and the Settings account tab ran every frame;
//! - the QR blur done on the UI thread when a QR arrives.

use std::collections::HashSet;
use std::time::Instant;

use eframe::egui;
use zalo_rust::chat::{ChatMessage, Thread};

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

fn inbox(threads: usize, messages_in_busy: usize) -> Vec<Thread> {
    (0..threads)
        .map(|k| {
            let count = if k == 0 { messages_in_busy } else { 20 };
            Thread {
                id: format!("{}", 1_000_000 + k),
                name: format!("Hội thoại {k}"),
                is_group: k % 4 == 0,
                messages: (0..count)
                    .map(|i| ChatMessage {
                        id: format!("{}", 7_000_000_000u64 + i as u64),
                        sender: "Người gửi".into(),
                        text: format!("Tin nhắn {i} nội dung thử nghiệm"),
                        ts: 1_700_000_000_000 + i as i64,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }
        })
        .collect()
}

/// The parts of one live pass that scale with the list, not with the batch.
fn live_pass_fixed_work(threads: &mut Vec<Thread>, touched_id: &str) {
    let live_ids: HashSet<String> = threads
        .iter()
        .filter(|u| !u.id.is_empty() && u.id != "0")
        .map(|u| u.id.clone())
        .collect();
    let touched: HashSet<String> = HashSet::from([touched_id.to_owned()]);
    let _ = zalo_rust::chat::deduplicate_touched(threads, &touched, Some(&live_ids));
    let _ = threads.iter().position(|t| t.id == touched_id);
    // persist_changed_threads: snapshot of the touched thread, list order, known threads.
    let snapshot: Vec<Thread> = threads.iter().filter(|t| touched.contains(&t.id)).cloned().collect();
    let order = zalo_rust::persist_queue::list_order(threads);
    let known: Vec<(String, String, bool)> =
        threads.iter().map(|t| (t.id.clone(), t.name.clone(), t.is_group)).collect();
    std::hint::black_box((snapshot, order, known));
}

#[test]
#[ignore = "Run explicitly to print the P5 measurements"]
fn live_pass_fixed_cost_and_login_screen_work() {
    for (threads, busy) in [(200, 500), (2_000, 2_000), (2_000, 10_000)] {
        let mut list = inbox(threads, busy);
        let busy_id = list[0].id.clone();
        let quiet_id = list[threads - 1].id.clone();
        let busy_us = median_us(|| live_pass_fixed_work(&mut list, &busy_id));
        let quiet_us = median_us(|| live_pass_fixed_work(&mut list, &quiet_id));
        eprintln!("live_pass_fixed[threads={threads},busy_msgs={busy}] touched_busy_us={busy_us} touched_quiet_us={quiet_us}");
    }

    let qr = egui::ColorImage::filled([57, 57], egui::Color32::WHITE);
    eprintln!(
        "qr_blur_57px_us={}",
        median_us(|| {
            std::hint::black_box(zalo_rust::gui::blur_qr_color_image(&qr));
        })
    );

    // Saved-account list: N plain (legacy) session files of ~8 KiB. Encrypted files on Windows
    // add one DPAPI unwrap and one AES-GCM open per file on top of this.
    let dir = tempfile::tempdir().unwrap();
    std::env::set_current_dir(dir.path()).unwrap();
    std::fs::create_dir_all("accounts").unwrap();
    for n in [1usize, 5, 10] {
        for i in 0..n {
            let padding = "x".repeat(8 * 1024);
            std::fs::write(
                format!("accounts/{}.json", 100_000 + i),
                format!(
                    "{{\"login\":{{\"uin\":\"{}\",\"display_name\":\"Tài khoản {i}\",\"phone\":\"\"}},\"cookie_pad\":\"{padding}\"}}",
                    100_000 + i
                ),
            )
            .unwrap();
        }
        let listed = zalo_rust::account_manager::list_saved_accounts("").len();
        assert_eq!(listed, n);
        eprintln!(
            "list_saved_accounts[n={n}]_us={}",
            median_us(|| {
                std::hint::black_box(zalo_rust::account_manager::list_saved_accounts(""));
            })
        );
    }
}
