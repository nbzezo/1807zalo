use zalo_rust::chat::ChatMessage;
use zalo_rust::in_chat_filter::{filter_indices, is_filtering, FilterCache, VisibleRows};
use zalo_rust::quote_index::{QuoteIndex, QuoteLookup};
use zalo_rust::thread_version::{fingerprint, ThreadVersion, FULL_CHECK_EVERY, TAIL_CHECK};
use zalo_rust::vn_search::{fold_vn_search, matches_vn_query, VnQuery};

const TEXTS: [&str; 14] = [
    "",
    "Tin nhắn về đường Nguyễn Huệ",
    "NGUYEN HUE 123",
    "ABC1234",
    "1234",
    "Đã gửi ảnh",
    "da gui anh",
    "ΣΟΦΟΣ Σ",
    "Ελληνικά ΟΔΟΣ",
    "İstanbul",
    "Straße",
    "  spaced  text ",
    "emoji 😀 Hẹn gặp",
    "Ừ, ok nhé",
];

const QUERIES: [&str; 16] = [
    "", "  ", "huệ", "hue", "HUE", "nguyen hue", "123", "da gui", "đã", "σοφος", "οδος", "i̇stanbul",
    "strasse", "spaced  text", "hen gap", "ư",
];

/// The filter as `workspace.rs` ran it before the cache (`theme::matches_vn_query`).
fn legacy_filter(messages: &[ChatMessage], raw: &str, starred_only: bool) -> Vec<usize> {
    let q_low = raw.trim().to_lowercase();
    let q_folded = fold_vn_search(&q_low);
    messages
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            (!starred_only || m.is_starred)
                && (q_low.is_empty()
                    || matches_vn_query(&m.text, &q_low, &q_folded)
                    || matches_vn_query(&m.sender, &q_low, &q_folded))
        })
        .map(|(i, _)| i)
        .collect()
}

fn messages() -> Vec<ChatMessage> {
    let mut out = Vec::new();
    for (i, text) in TEXTS.iter().enumerate() {
        out.push(ChatMessage {
            id: format!("m{i}"),
            text: (*text).to_string(),
            sender: if i.is_multiple_of(3) { "Người gửi 123".into() } else { "Bạn".into() },
            is_starred: i.is_multiple_of(2),
            ts: i as i64,
            ..Default::default()
        });
    }
    out
}

#[test]
fn prepared_query_matches_exactly_like_the_allocating_one() {
    for raw in QUERIES {
        let lower = raw.trim().to_lowercase();
        let folded = fold_vn_search(&lower);
        let mut query = VnQuery::new(raw);
        assert_eq!(query.lower(), lower);
        assert_eq!(query.folded(), folded);
        for text in TEXTS {
            assert_eq!(
                query.matches(text),
                matches_vn_query(text, &lower, &folded),
                "query {raw:?} text {text:?}"
            );
        }
    }
}

#[test]
fn filter_results_equal_the_old_filter_with_and_without_stars() {
    let msgs = messages();
    for raw in QUERIES {
        for starred_only in [false, true] {
            let mut query = VnQuery::new(raw);
            assert_eq!(
                filter_indices(&msgs, &mut query, starred_only),
                legacy_filter(&msgs, raw, starred_only),
                "query {raw:?} starred {starred_only}"
            );
        }
    }
    let mut query = VnQuery::new("123");
    assert_eq!(filter_indices(&msgs, &mut query, false), vec![0, 2, 3, 4, 6, 9, 12]);
}

#[test]
fn cache_is_reused_until_its_key_or_the_data_changes() {
    let mut msgs = messages();
    let mut cache = FilterCache::default();
    let count = cache.indices("acc", "t1", " hue ", false, 1, &msgs).len();
    assert_eq!(count, legacy_filter(&msgs, "hue", false).len());
    assert_eq!(cache.computed(), 1);
    assert_eq!(cache.indices("acc", "t1", "hue", false, 1, &msgs).len(), count);
    assert_eq!(cache.computed(), 1, "trimmed query is the same key");

    let starred = cache.indices("acc", "t1", "hue", true, 1, &msgs).to_vec();
    assert_eq!(starred, legacy_filter(&msgs, "hue", true));
    assert_eq!(cache.computed(), 2);
    cache.indices("acc", "t2", "hue", true, 1, &msgs);
    cache.indices("acc2", "t2", "hue", true, 1, &msgs);
    cache.indices("acc2", "t2", "huệ", true, 1, &msgs);
    assert_eq!(cache.computed(), 5);

    msgs[1].is_starred = true;
    let mut version = ThreadVersion::default();
    let v1 = version.observe(&msgs);
    msgs[3].is_starred = true;
    let v2 = version.observe(&msgs);
    assert_ne!(v1, v2);
    let fresh = cache.indices("acc2", "t2", "huệ", true, v2, &msgs).to_vec();
    assert_eq!(fresh, legacy_filter(&msgs, "huệ", true));
    assert_eq!(cache.computed(), 6);
    cache.clear();
    assert_eq!(cache.cached(), None);
}

#[test]
fn data_version_moves_on_bumps_and_on_unannounced_changes() {
    let mut msgs = messages();
    let mut version = ThreadVersion::default();
    let first = version.observe(&msgs);
    assert_eq!(version.observe(&msgs), first, "nothing changed");
    version.bump();
    let bumped = version.observe(&msgs);
    assert!(bumped > first);
    assert_eq!(version.current(), bumped);

    let before = fingerprint(&msgs);
    msgs[5].text.push('!');
    assert_ne!(fingerprint(&msgs), before, "text edit");
    let edited = version.observe(&msgs);
    assert!(edited > bumped);

    let before = fingerprint(&msgs);
    msgs[2].translation = Some("bản dịch".into());
    assert_ne!(fingerprint(&msgs), before, "translation");
    let before = fingerprint(&msgs);
    msgs[2].reactions.push("/-heart".into());
    assert_ne!(fingerprint(&msgs), before, "reaction");
    let before = fingerprint(&msgs);
    if let Some(last) = msgs.last_mut() {
        last.id = "server-id-1".into();
    }
    assert_ne!(fingerprint(&msgs), before, "pending message got its server id");
    let before = fingerprint(&msgs);
    msgs.remove(4);
    assert_ne!(fingerprint(&msgs), before, "delete");
}

#[test]
fn visible_rows_cover_the_tail_or_the_picked_list() {
    let tail = VisibleRows::tail(10, 4);
    assert_eq!(tail, VisibleRows::Tail { start: 6, end: 10 });
    assert_eq!(tail.len(), 4);
    assert_eq!(tail.get(0), Some(6));
    assert_eq!(tail.get(4), None);
    assert_eq!(tail.iter().collect::<Vec<_>>(), vec![6, 7, 8, 9]);
    assert_eq!(tail.span(1, 3).collect::<Vec<_>>(), vec![7, 8]);
    assert_eq!(tail.span(3, 99).collect::<Vec<_>>(), vec![9]);
    assert_eq!(VisibleRows::tail(3, 150).iter().collect::<Vec<_>>(), vec![0, 1, 2]);
    assert!(VisibleRows::tail(0, 150).is_empty());

    let picked = [2_usize, 5, 9];
    let rows = VisibleRows::Picked(&picked);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.get(1), Some(5));
    assert_eq!(rows.span(1, 3).collect::<Vec<_>>(), vec![5, 9]);
    assert_eq!(rows.span(5, 2).count(), 0);
}

#[test]
fn filtering_starts_with_a_query_or_the_star_flag() {
    assert!(!is_filtering("   ", false));
    assert!(is_filtering("   ", true));
    assert!(is_filtering(" a ", false));
}

#[test]
fn a_change_deep_in_history_is_seen_within_a_full_check_period() {
    let mut msgs: Vec<ChatMessage> = (0..TAIL_CHECK * 3)
        .map(|i| ChatMessage {
            id: format!("m{i}"),
            text: format!("tin {i}"),
            ts: i as i64,
            ..Default::default()
        })
        .collect();
    let mut version = ThreadVersion::default();
    let start = version.observe(&msgs);
    msgs[TAIL_CHECK - 1].is_starred = true;
    let mut seen_after = None;
    for frame in 1..=FULL_CHECK_EVERY {
        if version.observe(&msgs) != start {
            seen_after = Some(frame);
            break;
        }
    }
    assert!(seen_after.is_some(), "deep change never seen");

    let before = version.current();
    msgs.last_mut().into_iter().for_each(|m| m.text.push('!'));
    assert_ne!(version.observe(&msgs), before, "a change in the newest messages is seen at once");
    let before = version.current();
    msgs[0].id = "m0-renamed".into();
    assert_ne!(version.observe(&msgs), before, "the first message is checked every frame");
    let before = version.current();
    assert_eq!(version.observe(&msgs), before);
}

/// Opening a stored message adds its block and looks it up at once, before the next frame.
#[test]
fn a_message_added_with_a_bump_is_found_before_the_next_frame() {
    let mut msgs = messages();
    let added = ChatMessage { id: "987654321".into(), ..ChatMessage::default() };
    let (mut version, mut index) = (ThreadVersion::default(), QuoteIndex::default());
    let seen = version.observe(&msgs);
    assert_eq!(index.resolve("me", "g1", seen, &msgs, &added.id), QuoteLookup::Missing);
    msgs.push(added);
    version.bump();
    let found = index.resolve("me", "g1", version.current(), &msgs, "987654321");
    assert_eq!(found, QuoteLookup::Unique(msgs.len() - 1));
}
