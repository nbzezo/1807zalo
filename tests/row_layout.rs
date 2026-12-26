//! Pure tests of the culled chat list's row model (`src/row_layout.rs`).

use zalo_rust::row_layout::{
    draw_order, estimate_height, name_rows_apart, signature_of, stable_row_key, AnchorGuard, LayoutEpoch,
    RowLayout, RowShape, RowSpec, MAX_ANCHOR_OSCILLATIONS,
};

fn spec(key: &str, pos: usize, messages: Vec<usize>, sig: u64) -> RowSpec {
    RowSpec {
        key: key.to_owned(),
        pos,
        messages,
        shape: RowShape::Text { chars: 20, lines: 1 },
        divider: false,
        extra_lines: 0,
        signature: sig,
    }
}

fn layout_of(n: usize) -> RowLayout {
    let mut layout = RowLayout::default();
    layout.set_epoch(epoch(480));
    layout.rebuild((0..n).map(|i| spec(&format!("k{i}"), i, vec![i], 1)).collect());
    for i in 0..n {
        layout.record(i, 10.0 * (i as f32 + 1.0));
    }
    layout
}

fn epoch(width: i32) -> LayoutEpoch {
    LayoutEpoch {
        width,
        pixels_per_point: 1.0,
        font_size: 14.0,
        display: 0,
    }
}

#[test]
fn prefix_sums_follow_measured_heights() {
    let mut layout = layout_of(4);
    assert_eq!(layout.y_of(0), 0.0);
    assert_eq!(layout.y_of(1), 10.0);
    assert_eq!(layout.y_of(2), 30.0);
    assert_eq!(layout.y_of(3), 60.0);
    assert_eq!(layout.total(), 100.0);
}

#[test]
fn binary_search_finds_the_row_under_y() {
    let mut layout = layout_of(4);
    assert_eq!(layout.row_at(-5.0), Some(0));
    assert_eq!(layout.row_at(0.0), Some(0));
    assert_eq!(layout.row_at(9.9), Some(0));
    assert_eq!(layout.row_at(10.0), Some(1));
    assert_eq!(layout.row_at(59.0), Some(2));
    assert_eq!(layout.row_at(99.0), Some(3));
    assert_eq!(layout.row_at(1e6), Some(3));
    assert_eq!(layout.rows_between(15.0, 65.0), 1..4);
    assert_eq!(RowLayout::default().row_at(0.0), None);
}

#[test]
fn remeasure_moves_rows_below_only() {
    let mut layout = layout_of(4);
    let delta = layout.record(1, 220.0);
    assert_eq!(delta, 200.0);
    assert_eq!(layout.y_of(1), 10.0);
    assert_eq!(layout.y_of(2), 230.0);
    assert_eq!(layout.total(), 300.0);
}

#[test]
fn heights_survive_rebuild_while_the_signature_holds() {
    let mut layout = layout_of(3);
    layout.rebuild(vec![
        spec("new", 0, vec![0], 1),
        spec("k0", 1, vec![1], 1),
        spec("k1", 2, vec![2], 1),
        spec("k2", 3, vec![3], 9),
    ]);
    assert!(!layout.is_measured(0));
    assert!(layout.is_measured(1));
    assert_eq!(layout.height(1), 10.0);
    assert_eq!(layout.height(2), 20.0);
    // k2's content changed: not measured, but its old height is the estimate.
    assert!(!layout.is_measured(3));
    assert_eq!(layout.height(3), 30.0);
}

#[test]
fn neighbour_regrouping_invalidates_by_signature() {
    let sig = |prev_same: bool, next_same: bool| signature_of(&("text", 20usize, prev_same, next_same));
    let mut layout = RowLayout::default();
    layout.rebuild(vec![spec("a", 0, vec![0], sig(false, false)), spec("b", 1, vec![1], sig(false, false))]);
    layout.record(0, 40.0);
    layout.record(1, 40.0);
    // A message from the same sender lands after "b": "b" now groups with its next row.
    layout.rebuild(vec![
        spec("a", 0, vec![0], sig(false, false)),
        spec("b", 1, vec![1], sig(false, true)),
        spec("c", 2, vec![2], sig(true, false)),
    ]);
    assert!(layout.is_measured(0));
    assert!(!layout.is_measured(1));
    assert!(!layout.is_measured(2));
}

#[test]
fn epoch_change_drops_every_measurement() {
    let mut layout = layout_of(3);
    assert!(!layout.set_epoch(epoch(480)));
    assert!(layout.set_epoch(epoch(520)));
    assert!((0..3).all(|r| !layout.is_measured(r)));
    layout.rebuild((0..3).map(|i| spec(&format!("k{i}"), i, vec![i], 1)).collect());
    assert!((0..3).all(|r| !layout.is_measured(r)));
}

#[test]
fn album_members_map_to_their_row() {
    let mut layout = RowLayout::default();
    let mut album = spec("photo1", 1, vec![4, 5, 6], 1);
    album.shape = RowShape::Album { count: 3 };
    layout.rebuild(vec![spec("t", 0, vec![3], 1), album, spec("u", 4, vec![7], 1)]);
    assert_eq!(layout.row_of_message(3), Some(0));
    assert_eq!(layout.row_of_message(5), Some(1));
    assert_eq!(layout.row_of_message(6), Some(1));
    assert_eq!(layout.row_of_message(7), Some(2));
    assert_eq!(layout.pos(2), 4);
    assert_eq!(layout.messages(1), &[4, 5, 6]);
}

#[test]
fn pending_message_keeps_its_row_when_the_server_id_arrives() {
    let before = stable_row_key("cli-77", "out_123");
    let after = stable_row_key("cli-77", "8812345");
    assert_eq!(before, after);
    assert_eq!(stable_row_key("", "8812345"), "8812345");
    assert_eq!(stable_row_key("  ", "8812345"), "8812345");

    let mut layout = RowLayout::default();
    layout.rebuild(vec![spec(before, 0, vec![0], 1)]);
    layout.record(0, 64.0);
    layout.rebuild(vec![spec(after, 0, vec![0], 1)]);
    assert!(layout.is_measured(0));
    assert_eq!(layout.height(0), 64.0);
}

#[test]
fn duplicate_keys_become_distinct_rows() {
    let mut layout = RowLayout::default();
    layout.rebuild(vec![spec("dup", 0, vec![0], 1), spec("dup", 1, vec![1], 1)]);
    assert_eq!(layout.len(), 2);
    assert_ne!(layout.key(0), layout.key(1));
    assert_eq!(layout.row_of_key("dup"), Some(0));
}

#[test]
fn rows_named_apart_have_a_key_each() {
    let mut rows: Vec<_> = ["a", "b", "a", "a"].iter().enumerate().map(|(i, key)| spec(key, i, vec![i], 1)).collect();
    name_rows_apart(&mut rows);
    assert_eq!(rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["a", "b", "a#1", "a#2"]);
}

#[test]
fn anchor_shift_follows_inserted_rows_and_falls_back_to_neighbours() {
    let mut layout = layout_of(10);
    let top = layout.y_of(5) + 3.0;
    let anchor = layout.capture_anchor(top).expect("anchor");
    assert_eq!(anchor.key(), Some("k5"));

    let mut specs = vec![spec("x", 0, vec![0], 1), spec("y", 1, vec![1], 1)];
    specs.extend((0..10).map(|i| spec(&format!("k{i}"), i + 2, vec![i + 2], 1)));
    layout.rebuild(specs);
    let inserted = layout.height(0) + layout.height(1);
    let shift = layout.anchor_shift(&anchor).expect("shift");
    assert!((shift - inserted).abs() < 1e-3);

    // The anchored row (60 pt) disappears: its next neighbour keeps its own old position,
    // so it moves by the row inserted above minus the removed row.
    let mut specs: Vec<RowSpec> = (0..10)
        .filter(|&i| i != 5)
        .map(|i| spec(&format!("k{i}"), i, vec![i], 1))
        .collect();
    specs.insert(0, spec("z", 0, vec![0], 1));
    layout.rebuild(specs);
    let shift = layout.anchor_shift(&anchor).expect("fallback");
    assert!((shift - (layout.height(0) - 60.0)).abs() < 1e-3);
}

#[test]
fn estimates_scale_with_content() {
    let short = spec("a", 0, vec![0], 1);
    let mut long = short.clone();
    long.shape = RowShape::Text { chars: 2_000, lines: 1 };
    assert!(estimate_height(&long, 400.0) > estimate_height(&short, 400.0) * 5.0);
    let mut image = short.clone();
    image.shape = RowShape::Image { size: Some([1000, 2000]) };
    let h = estimate_height(&image, 400.0);
    assert!(h > 300.0 && h < 350.0, "{h}");
    let mut divider = short.clone();
    divider.divider = true;
    assert!(estimate_height(&divider, 400.0) > estimate_height(&short, 400.0));
}

#[test]
fn guard_trips_only_on_alternating_remeasure_corrections() {
    let mut guard = AnchorGuard::default();
    for _ in 0..20 {
        assert!(!guard.observe(12.0, false), "first measurements never trip");
    }
    for _ in 0..20 {
        assert!(!guard.observe(5.0, true), "a growing row keeps one direction");
    }
    let mut tripped_at = None;
    for i in 0..10u32 {
        let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
        if guard.observe(8.0 * sign, true) {
            tripped_at = Some(i);
            break;
        }
    }
    // The first alternating step follows a same-direction run, so it does not count yet:
    // the guard trips on the step after MAX_ANCHOR_OSCILLATIONS direction flips.
    assert_eq!(tripped_at, Some(MAX_ANCHOR_OSCILLATIONS + 1));
    assert!(guard.tripped());
    assert!(!guard.observe(8.0, true), "trips once");
}

#[test]
fn draw_order_merges_band_and_pins() {
    assert_eq!(draw_order(3..6, &[1, 4, 9, 20], 10), vec![1, 3, 4, 5, 9]);
}

#[test]
fn new_message_count_stops_at_the_seen_key() {
    use zalo_rust::row_layout::newer_than;
    let keys = ["e", "d", "c", "b", "a"];
    assert_eq!(newer_than(keys.iter().map(|k| (*k, false)), "c", 99), 2);
    assert_eq!(newer_than(keys.iter().map(|k| (*k, false)), "e", 99), 0);
    assert_eq!(newer_than(keys.iter().map(|k| (*k, false)), "b", 2), 2);
    assert_eq!(newer_than(keys.iter().map(|k| (*k, false)), "zz", 3), 3);
}

#[test]
fn own_messages_below_the_reading_position_are_not_new() {
    use zalo_rust::row_layout::newer_than;
    let rows = [("e", true), ("d", false), ("c", true), ("b", false)];
    assert_eq!(newer_than(rows.into_iter(), "b", 99), 1);
    assert_eq!(newer_than(rows.into_iter().take(1).chain([("d", false)]), "d", 99), 0, "one sent from the phone");
}
