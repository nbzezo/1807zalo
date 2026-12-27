//! Pure tests of the culled chat list's row model (`src/row_layout.rs`).

use zalo_rust::row_layout::{estimate_height, name_rows_apart, RowShape, RowSpec};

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

#[test]
fn rows_named_apart_have_a_key_each() {
    let mut rows: Vec<_> = ["a", "b", "a", "a"].iter().enumerate().map(|(i, key)| spec(key, i, vec![i], 1)).collect();
    name_rows_apart(&mut rows);
    assert_eq!(rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["a", "b", "a#1", "a#2"]);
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
