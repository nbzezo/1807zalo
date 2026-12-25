//! Synthetic chat-list baseline: per-frame filter, quote lookup, merge and history read cost
//! for conversations of 150 to 50 000 messages, 30% of them quotes.
//!
//! Run in release and compare `name=value` lines before and after a change:
//! `cargo test --release --locked --test chat_list_baseline -- --ignored --nocapture`
use std::collections::HashSet;
use std::time::Instant;

use serde_json::Value;
use zalo_rust::chat::{merge_thread_into, ChatMessage, SidebarMember, Thread};
use zalo_rust::ui_core::navigation::fold_vn_search;
use zalo_rust::in_chat_filter::{filter_indices, FilterCache, VisibleRows};
use zalo_rust::member_lookup::{build_member_maps, MemberLookup};
use zalo_rust::message_navigation::{message_matches_reference, unique_reference_index};
use zalo_rust::quote_index::QuoteIndex;
use zalo_rust::store::{MessageStore, StoredMessage};
use zalo_rust::thread_version::{fingerprint, ThreadVersion, FULL_CHECK_EVERY};
use zalo_rust::vn_search::VnQuery;

const SIZES: [usize; 4] = [150, 1_000, 10_000, 50_000];
const WINDOW: usize = 150;
const QUERY: &str = "Huệ 12";
const BASE_TS: i64 = 1_700_000_000_000;

fn message(i: usize) -> ChatMessage {
    let mut m = ChatMessage {
        id: (7_000_000_000_u64 + i as u64).to_string(),
        client_message_id: (9_000_000_000_u64 + i as u64).to_string(),
        sender: format!("Người dùng {}", i % 20),
        text: format!("Tin nhắn thử nghiệm số {i} về đường Nguyễn Huệ, quận {}", i % 12),
        ts: BASE_TS + i as i64 * 1_000,
        is_outgoing: i.is_multiple_of(7),
        is_starred: i.is_multiple_of(50),
        ..Default::default()
    };
    m.wire_ref.server_id = Some(Value::from(7_000_000_000_u64 + i as u64));
    m.wire_ref.client_id = Some(Value::from(9_000_000_000_u64 + i as u64));
    if i > 0 && i % 10 < 3 {
        let back = 1 + (i * 7) % i.min(500);
        let target = i - back;
        m.reply_to_id = Some((9_000_000_000_u64 + target as u64).to_string());
        m.reply_to_text = Some(format!("Tin nhắn thử nghiệm số {target}"));
    }
    m
}

fn thread(n: usize) -> Thread {
    Thread {
        id: "baseline".into(),
        name: "Nhóm thử nghiệm".into(),
        is_group: true,
        messages: (0..n).map(message).collect(),
        ..Default::default()
    }
}

/// The in-chat filter as `workspace.rs` ran it before 4a.2 (`theme::matches_vn_query`).
fn legacy_matches(haystack: &str, q_low: &str, q_folded: &str) -> bool {
    if q_low.is_empty() {
        return true;
    }
    if haystack.to_lowercase().contains(q_low) {
        return true;
    }
    !q_folded.is_empty() && fold_vn_search(haystack).contains(q_folded)
}

fn legacy_filter(messages: &[ChatMessage], query: &str, starred_only: bool) -> Vec<usize> {
    let q_low = query.trim().to_lowercase();
    let q_folded = fold_vn_search(&q_low);
    messages
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            (!starred_only || m.is_starred)
                && (q_low.is_empty()
                    || legacy_matches(&m.text, &q_low, &q_folded)
                    || legacy_matches(&m.sender, &q_low, &q_folded))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Median of `runs` timings of `f`, in microseconds.
fn median_us(runs: usize, mut f: impl FnMut()) -> u128 {
    let mut times: Vec<u128> = (0..runs)
        .map(|_| {
            let started = Instant::now();
            f();
            started.elapsed().as_micros()
        })
        .collect();
    times.sort_unstable();
    times[times.len() / 2]
}

fn runs_for(n: usize) -> usize {
    if n >= 10_000 {
        5
    } else {
        21
    }
}

fn filter_numbers(n: usize, t: &Thread) {
    let runs = runs_for(n);
    let mut hits = 0;
    let us = median_us(runs, || hits = legacy_filter(&t.messages, QUERY, false).len());
    println!("filter_search_scan_{n}_us={us}");
    println!("filter_search_hits_{n}={hits}");
    println!("filter_search_frame_{n}_us={}", us * 2);
    let us = median_us(runs, || hits = legacy_filter(&t.messages, "", true).len());
    println!("filter_starred_scan_{n}_us={us}");
    let us = median_us(runs, || {
        let all = legacy_filter(&t.messages, "", false);
        let skip = all.len().saturating_sub(WINDOW);
        hits = all[skip..].to_vec().len();
    });
    println!("filter_none_tail_{n}_us={us}");

    let us = median_us(runs, || {
        hits = filter_indices(&t.messages, &mut VnQuery::new(QUERY), false).len()
    });
    println!("filter_search_scan_new_{n}_us={us}");
    let mut cache = FilterCache::default();
    cache.indices("acc", &t.id, QUERY, false, 1, &t.messages);
    let us = median_us(runs, || {
        hits = cache.indices("acc", &t.id, QUERY, false, 1, &t.messages).len()
            + cache.indices("acc", &t.id, QUERY, false, 1, &t.messages).len();
    });
    println!("filter_search_frame_cached_{n}_us={us}");
    let us = median_us(runs, || hits = VisibleRows::tail(t.messages.len(), WINDOW).iter().count());
    println!("filter_none_tail_new_{n}_us={us}");
    let mut print = 0;
    let us = median_us(runs, || print = fingerprint(&t.messages));
    assert_ne!(print, 0);
    println!("thread_fingerprint_full_{n}_us={us}");
    let mut version = ThreadVersion::default();
    let first = version.observe(&t.messages);
    let mut times: Vec<u128> = (0..FULL_CHECK_EVERY * 2)
        .map(|_| {
            let started = Instant::now();
            assert_eq!(version.observe(&t.messages), first);
            started.elapsed().as_nanos()
        })
        .collect();
    let mean = times.iter().sum::<u128>() / times.len() as u128;
    times.sort_unstable();
    println!("thread_version_frame_median_{n}_ns={}", times[times.len() / 2]);
    println!("thread_version_frame_mean_{n}_ns={mean}");
}

fn quote_numbers(n: usize, t: &Thread) {
    let runs = runs_for(n);
    let tail = &t.messages[t.messages.len().saturating_sub(WINDOW)..];
    let mut found = 0;
    let us = median_us(runs, || {
        found = tail
            .iter()
            .filter_map(|m| m.reply_to_id.as_deref())
            .filter(|rid| {
                t.messages
                    .iter()
                    .any(|other| message_matches_reference(other, rid))
            })
            .count();
    });
    println!("quote_draw_window_{n}_us={us}");
    println!("quote_draw_window_found_{n}={found}");
    let reference = (9_000_000_000_u64 + (n / 3) as u64).to_string();
    let mut index = None;
    let us = median_us(runs, || index = unique_reference_index(&t.messages, &reference));
    assert_eq!(index, Some(n / 3));
    println!("quote_click_{n}_us={us}");

    let mut index = QuoteIndex::default();
    let us = median_us(runs, || index = QuoteIndex::build(&t.messages));
    println!("quote_index_build_{n}_us={us}");
    let us = median_us(runs, || {
        found = tail
            .iter()
            .filter_map(|m| m.reply_to_id.as_deref())
            .filter(|rid| index.lookup(&t.messages, rid).unique().is_some())
            .count();
    });
    println!("quote_draw_window_index_{n}_us={us}");
    println!("quote_draw_window_index_found_{n}={found}");
}

fn merge_numbers(n: usize, t: &Thread) {
    for added in [1_usize, 10, 100] {
        let mut times = Vec::new();
        for _ in 0..runs_for(n).min(7) {
            let mut target = t.clone();
            let incoming = Thread {
                id: t.id.clone(),
                name: t.name.clone(),
                is_group: true,
                messages: (n..n + added).map(message).collect(),
                ..Default::default()
            };
            let started = Instant::now();
            merge_thread_into(&mut target, incoming, true);
            times.push(started.elapsed().as_micros());
            assert_eq!(target.messages.len(), n + added);
        }
        times.sort_unstable();
        println!("merge_{added}_into_{n}_us={}", times[times.len() / 2]);
    }
    let us = median_us(runs_for(n), || {
        let ids: HashSet<String> = t
            .messages
            .iter()
            .filter(|m| !m.id.is_empty())
            .map(|m| m.id.clone())
            .collect();
        assert_eq!(ids.len(), n);
    });
    println!("merge_old_ids_copy_{n}_us={us}");
}

fn sqlite_numbers(n: usize, t: &Thread) {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.conn.execute_batch("BEGIN").unwrap();
    for m in &t.messages {
        store
            .upsert_message(&StoredMessage {
                msg_id: m.id.clone(),
                thread_id: t.id.clone(),
                sender_id: "synthetic".into(),
                sender_name: m.sender.clone(),
                text: m.text.clone(),
                msg_type: "webchat".into(),
                ts: m.ts,
                is_outgoing: m.is_outgoing,
                raw_json: "{}".into(),
            })
            .unwrap();
    }
    store.conn.execute_batch("COMMIT").unwrap();
    let mut haves = vec![n.min(1_000)];
    if n > 1_000 {
        haves.push(n);
    }
    for have in haves {
        let limit = zalo_rust::history_sync::compute_local_db_window(have, 0);
        let mut rows = 0;
        let us = median_us(runs_for(n).min(9), || {
            rows = store.messages_for(&t.id, limit).unwrap().len();
        });
        println!("sqlite_have_plus_300_{n}_have_{have}_us={us}");
        println!("sqlite_have_plus_300_{n}_have_{have}_rows={rows}");
    }
}

/// Group sender maps: rebuilt every frame before 4a.2, a fingerprint check after.
fn member_numbers() {
    let threads: Vec<Thread> = (0..2_000)
        .map(|i| Thread {
            id: format!("u{i}"),
            name: format!("Liên hệ {i}"),
            avatar: Some(format!("https://example.invalid/avatar/{i}.jpg")),
            ..Default::default()
        })
        .collect();
    let members: Vec<SidebarMember> = (0..300)
        .map(|i| SidebarMember {
            id: format!("u{}", i * 3),
            name: format!("Thành viên {i}"),
            avatar: Some(format!("https://example.invalid/member/{i}.jpg")),
            role: String::new(),
        })
        .collect();
    let mut size = 0;
    let us = median_us(21, || size = build_member_maps(&threads, &members).names.len());
    println!("member_maps_rebuild_2000_contacts_us={us}");
    let mut lookup = MemberLookup::default();
    lookup.ensure("acc", "g", &threads, &members);
    let us = median_us(21, || lookup.ensure("acc", "g", &threads, &members));
    assert_eq!(lookup.builds(), 1);
    assert!(size > 0);
    println!("member_lookup_frame_2000_contacts_us={us}");
}

#[test]
#[ignore = "Run explicitly in release mode to measure the synthetic chat-list baseline"]
fn chat_list_baseline() {
    member_numbers();
    for n in SIZES {
        let t = thread(n);
        filter_numbers(n, &t);
        quote_numbers(n, &t);
        merge_numbers(n, &t);
        sqlite_numbers(n, &t);
    }
}

/// One headless frame of a chat list of `n` text rows, culled or not, at `offset` (`None`:
/// the bottom). Rows are a framed label of the message text with a quote line on 30% of
/// them, the shape of a plain bubble. Returns rows drawn in the displayed pass.
fn culled_list_frame(
    ctx: &eframe::egui::Context,
    t: &Thread,
    layout: &mut zalo_rust::row_layout::RowLayout,
    scroll: &mut zalo_rust::gui::chat_culling::ChatScroll,
    cull: bool,
    time: f64,
) -> usize {
    use eframe::egui;
    use zalo_rust::gui::chat_culling::{apply_stored_offset, draw_rows, scroll_area_id, DrawRows, ShownArea};
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 900.0))),
        time: Some(time),
        ..Default::default()
    };
    let mut drawn = 0;
    ctx.run_pass(input, |ctx| {
        ctx.root_ui(|root| egui::CentralPanel::default().show(root, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let id = scroll_area_id(ui, "bench");
            scroll.before_show(ctx, id, layout, 900.0, None);
            let area = egui::ScrollArea::vertical()
                .id_salt("bench")
                .auto_shrink([false, false])
                .stick_to_bottom(true);
            let out = apply_stored_offset(ctx, id, area).show_viewport(ui, |ui, viewport| {
                    let content_top = ui.max_rect().top();
                    let opts = DrawRows {
                        content_top,
                        viewport,
                        cull,
                        overscan: zalo_rust::row_layout::OVERSCAN_PT,
                        pinned: &[],
                        measure_above: None,
                    };
                    draw_rows(ui, layout, &opts, |ui, _row, pos| {
                        let m = &t.messages[pos];
                        egui::Frame::new()
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                if let Some(q) = &m.reply_to_text {
                                    ui.label(q);
                                }
                                ui.label(&m.text);
                            });
                        ui.add_space(4.0);
                    })
                });
            drawn = out.inner.drawn.len();
            scroll.after_show(
                ctx,
                layout,
                ShownArea {
                    id: out.id,
                    offset_y: out.state.unclamped_offset().y,
                    content_h: out.content_size.y,
                    inner_h: out.inner_rect.height(),
                },
                &out.inner,
                None,
            );
        }));
    })
            .drop_without_applying_deltas();
    drawn
}

fn culling_numbers(n: usize, t: &Thread) {
    use zalo_rust::row_layout::{RowLayout, RowShape, RowSpec};
    let specs = || -> Vec<RowSpec> {
        t.messages
            .iter()
            .enumerate()
            .map(|(i, m)| RowSpec {
                key: m.client_message_id.clone(),
                pos: i,
                messages: vec![i],
                shape: RowShape::Text {
                    chars: m.text.chars().count(),
                    lines: 1,
                },
                divider: false,
                extra_lines: 2 * u8::from(m.reply_to_id.is_some()),
                signature: 1,
            })
            .collect()
    };
    let us = median_us(runs_for(n), || {
        let mut layout = RowLayout::default();
        layout.rebuild(specs());
        std::hint::black_box(layout.total());
    });
    println!("rows_layout_rebuild_{n}_us={us}");
    for cull in [false, true] {
        let ctx = eframe::egui::Context::default();
        let mut layout = RowLayout::default();
        layout.rebuild(specs());
        let mut scroll = zalo_rust::gui::chat_culling::ChatScroll::default();
        let mut time = 0.0;
        for _ in 0..5 {
            time += 1.0 / 60.0;
            culled_list_frame(&ctx, t, &mut layout, &mut scroll, cull, time);
        }
        let mut drawn = 0;
        let us = median_us(runs_for(n), || {
            time += 1.0 / 60.0;
            drawn = culled_list_frame(&ctx, t, &mut layout, &mut scroll, cull, time);
        });
        let tag = if cull { "culled" } else { "full" };
        println!("rows_frame_{tag}_{n}_us={us}");
        println!("rows_drawn_{tag}_{n}={drawn}");
    }
}

#[test]
#[ignore = "Run explicitly in release mode to measure row culling (wave 4b)"]
fn chat_rows_culling_baseline() {
    for n in [WINDOW, 1_000, 10_000] {
        let mut t = thread(n);
        t.messages.truncate(n);
        culling_numbers(n, &t);
    }
}
