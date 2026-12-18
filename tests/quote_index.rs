use serde_json::Value;
use zalo_rust::chat::ChatMessage;
use zalo_rust::message_navigation::unique_reference_index;
use zalo_rust::quote_index::{reference_ids, scan_lookup, QuoteIndex, QuoteLookup};

fn msg(id: &str, client: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        client_message_id: client.into(),
        ..Default::default()
    }
}

fn with_wire(mut m: ChatMessage, server: Option<Value>, client: Option<Value>) -> ChatMessage {
    m.wire_ref.server_id = server;
    m.wire_ref.client_id = client;
    m
}

/// The index must agree with the linear scan, and `Unique` with the old unique lookup.
fn assert_agrees(index: &mut QuoteIndex, messages: &[ChatMessage], reference: &str) -> QuoteLookup {
    let found = index.lookup(messages, reference);
    assert_eq!(found, scan_lookup(messages, reference), "reference {reference:?}");
    assert_eq!(
        found.unique(),
        unique_reference_index(messages, reference),
        "reference {reference:?}"
    );
    found
}

#[test]
fn every_id_namespace_resolves_to_one_message() {
    let messages = vec![
        msg("100", "c100"),
        with_wire(msg("", "c200"), Some(Value::from(200_u64)), Some(Value::from("w200"))),
        msg("300", ""),
    ];
    let mut index = QuoteIndex::build(&messages);
    assert_eq!(assert_agrees(&mut index, &messages, "100"), QuoteLookup::Unique(0));
    assert_eq!(assert_agrees(&mut index, &messages, "c100"), QuoteLookup::Unique(0));
    assert_eq!(assert_agrees(&mut index, &messages, "200"), QuoteLookup::Unique(1));
    assert_eq!(assert_agrees(&mut index, &messages, "w200"), QuoteLookup::Unique(1));
    assert_eq!(assert_agrees(&mut index, &messages, "c200"), QuoteLookup::Unique(1));
    assert_eq!(assert_agrees(&mut index, &messages, "300"), QuoteLookup::Unique(2));
    assert_eq!(assert_agrees(&mut index, &messages, "400"), QuoteLookup::Missing);
}

#[test]
fn one_message_with_the_same_id_in_several_places_counts_once() {
    let messages = vec![
        with_wire(msg("555", "555"), Some(Value::from(555_u64)), Some(Value::from("555"))),
        msg("556", ""),
    ];
    assert_eq!(reference_ids(&messages[0]), vec!["555".to_string()]);
    let mut index = QuoteIndex::build(&messages);
    assert_eq!(assert_agrees(&mut index, &messages, "555"), QuoteLookup::Unique(0));
}

#[test]
fn an_id_carried_by_two_messages_is_a_duplicate() {
    let messages = vec![msg("1", "dup"), msg("2", ""), msg("3", "dup"), msg("4", "1")];
    let mut index = QuoteIndex::build(&messages);
    assert_eq!(assert_agrees(&mut index, &messages, "dup"), QuoteLookup::Duplicate);
    assert_eq!(assert_agrees(&mut index, &messages, "1"), QuoteLookup::Duplicate);
    assert_eq!(assert_agrees(&mut index, &messages, "2"), QuoteLookup::Unique(1));
    assert_eq!(QuoteLookup::Duplicate.unique(), None);
}

#[test]
fn leading_zeros_are_kept_and_empty_or_zero_ids_never_match() {
    let messages = vec![
        msg("007", ""),
        with_wire(msg("", ""), Some(Value::from(7_u64)), None),
        msg("0", "000"),
        with_wire(msg(" ", ""), Some(Value::from("")), Some(Value::from(0_u64))),
    ];
    let mut index = QuoteIndex::build(&messages);
    assert_eq!(assert_agrees(&mut index, &messages, "007"), QuoteLookup::Unique(0));
    assert_eq!(assert_agrees(&mut index, &messages, "7"), QuoteLookup::Unique(1));
    for reference in ["", " ", "0", "000", "00"] {
        assert_eq!(assert_agrees(&mut index, &messages, reference), QuoteLookup::Missing);
    }
    assert!(reference_ids(&messages[2]).is_empty());
    assert!(reference_ids(&messages[3]).is_empty());
}

#[test]
fn an_id_changed_in_place_is_caught_before_the_index_is_rebuilt() {
    let mut messages = vec![msg("local-1", "cli-1"), msg("2", ""), msg("3", "")];
    let mut index = QuoteIndex::default();
    index.ensure("acc", "t", 1, &messages);
    assert_eq!(assert_agrees(&mut index, &messages, "local-1"), QuoteLookup::Unique(0));
    messages[0].id = "server-1".into();
    assert_eq!(assert_agrees(&mut index, &messages, "local-1"), QuoteLookup::Missing);
    assert!(index.is_stale());
    assert_eq!(assert_agrees(&mut index, &messages, "server-1"), QuoteLookup::Unique(0));
    assert_eq!(assert_agrees(&mut index, &messages, "cli-1"), QuoteLookup::Unique(0));
    let builds = index.builds();
    index.ensure("acc", "t", 1, &messages);
    assert_eq!(index.builds(), builds + 1, "a stale index rebuilds even on the same version");
    assert!(!index.is_stale());
    assert_eq!(assert_agrees(&mut index, &messages, "server-1"), QuoteLookup::Unique(0));
}

#[test]
fn inserting_older_messages_or_reordering_never_returns_a_wrong_index() {
    let mut messages = vec![msg("10", ""), msg("11", ""), msg("12", "")];
    let mut index = QuoteIndex::build(&messages);
    messages.insert(0, msg("9", ""));
    messages.insert(0, msg("8", ""));
    assert_eq!(assert_agrees(&mut index, &messages, "11"), QuoteLookup::Unique(3));
    assert_eq!(assert_agrees(&mut index, &messages, "8"), QuoteLookup::Unique(0));

    let mut index = QuoteIndex::build(&messages);
    messages.reverse();
    for (reference, expected) in [("8", 4), ("9", 3), ("10", 2), ("11", 1), ("12", 0)] {
        assert_eq!(assert_agrees(&mut index, &messages, reference), QuoteLookup::Unique(expected));
    }
}

#[test]
fn a_deleted_message_is_missing() {
    let mut messages = vec![msg("1", ""), msg("2", ""), msg("3", "")];
    let mut index = QuoteIndex::build(&messages);
    messages.remove(1);
    assert_eq!(assert_agrees(&mut index, &messages, "2"), QuoteLookup::Missing);
    assert_eq!(assert_agrees(&mut index, &messages, "3"), QuoteLookup::Unique(1));
    messages.clear();
    assert_eq!(assert_agrees(&mut index, &messages, "1"), QuoteLookup::Missing);
}

#[test]
fn ensure_rebuilds_only_when_the_key_changes() {
    let messages = vec![msg("1", ""), msg("2", "")];
    let mut index = QuoteIndex::default();
    index.ensure("acc", "t", 1, &messages);
    index.ensure("acc", "t", 1, &messages);
    assert_eq!(index.builds(), 1);
    index.ensure("acc", "t", 2, &messages);
    index.ensure("acc", "t2", 2, &messages);
    index.ensure("acc2", "t2", 2, &messages);
    assert_eq!(index.builds(), 4);
    index.clear();
    assert_eq!(index.lookup(&messages, "1"), QuoteLookup::Missing);
    index.ensure("acc2", "t2", 2, &messages);
    assert_eq!(index.builds(), 5);
}

#[test]
fn index_matches_the_scan_on_a_mixed_conversation() {
    let mut messages = Vec::new();
    for i in 0..300_u64 {
        let mut m = msg(&(1_000 + i).to_string(), &format!("{}", 5_000 + i % 250));
        if i.is_multiple_of(7) {
            m = with_wire(m, Some(Value::from(1_000 + i)), Some(Value::from(9_000 + i / 2)));
        }
        messages.push(m);
    }
    let mut index = QuoteIndex::build(&messages);
    for reference in (900..1_400_u64)
        .chain(4_990..5_260)
        .chain(8_990..9_160)
        .map(|n| n.to_string())
    {
        assert_agrees(&mut index, &messages, &reference);
    }
}

#[test]
fn large_and_negative_wire_integers_match_their_decimal_text() {
    let messages = vec![
        with_wire(msg("", ""), Some(Value::from(u64::MAX)), Some(Value::from(-42_i64))),
        with_wire(msg("", ""), Some(Value::from(1.5)), Some(Value::from(1_234_567_890_123_u64))),
    ];
    let mut index = QuoteIndex::build(&messages);
    assert_eq!(
        assert_agrees(&mut index, &messages, &u64::MAX.to_string()),
        QuoteLookup::Unique(0)
    );
    assert_eq!(assert_agrees(&mut index, &messages, "-42"), QuoteLookup::Unique(0));
    assert_eq!(assert_agrees(&mut index, &messages, "1234567890123"), QuoteLookup::Unique(1));
    assert_eq!(assert_agrees(&mut index, &messages, "1.5"), QuoteLookup::Missing);
}
