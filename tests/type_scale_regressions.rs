//! Regression suite for the GUI type scale (UI/UX plan, wave 2, PR-4) and the count pills that
//! grew to the new caption size (PR-5a). Pure functions only.

use zalo_rust::ui_core::count_pill::{
    badge_count_label, badge_pill_width, BADGE_PILL_HEIGHT, BADGE_PILL_MIN_WIDTH,
};
use zalo_rust::ui_core::type_scale::{
    line_height, map_legacy_size, size, TextRole, ALL_ROLES, MIN_TEXT_SIZE, READING_ROLES,
};

#[test]
fn every_text_role_is_at_least_the_minimum_size() {
    for role in ALL_ROLES {
        assert!(size(role) >= MIN_TEXT_SIZE, "{role:?} is {} < {MIN_TEXT_SIZE}", size(role));
    }
    assert!((MIN_TEXT_SIZE - 11.0).abs() < f32::EPSILON);
}

#[test]
fn reading_roles_grow_strictly_from_caption_to_heading() {
    for pair in READING_ROLES.windows(2) {
        assert!(
            size(pair[0]) < size(pair[1]),
            "{:?} ({}) must be smaller than {:?} ({})",
            pair[0],
            size(pair[0]),
            pair[1],
            size(pair[1])
        );
    }
    assert_eq!(READING_ROLES[0], TextRole::Caption);
    assert_eq!(READING_ROLES[4], TextRole::Heading);
}

#[test]
fn scale_matches_the_documented_tokens() {
    let expected = [
        (TextRole::Caption, 11.0, 15.0),
        (TextRole::Label, 12.0, 16.0),
        (TextRole::Body, 13.5, 19.0),
        (TextRole::Title, 15.0, 20.0),
        (TextRole::Heading, 18.0, 24.0),
    ];
    for (role, s, lh) in expected {
        assert!((size(role) - s).abs() < f32::EPSILON, "{role:?} size");
        assert!((line_height(role) - lh).abs() < f32::EPSILON, "{role:?} line height");
    }
}

#[test]
fn line_height_leaves_room_for_vietnamese_diacritics() {
    for role in ALL_ROLES {
        assert!(
            line_height(role) >= 1.3 * size(role),
            "{role:?}: line height {} < 1.3 x {}",
            line_height(role),
            size(role)
        );
    }
}

#[test]
fn legacy_sizes_map_to_the_planned_roles() {
    for px in [7.5, 8.8, 9.5, 10.5, 11.0, 11.5, 11.8] {
        assert_eq!(map_legacy_size(px), TextRole::Caption, "{px}");
    }
    for px in [12.0, 12.2, 12.5, 12.8] {
        assert_eq!(map_legacy_size(px), TextRole::Label, "{px}");
    }
    for px in [13.0, 13.5, 13.8, 14.0, 14.2] {
        assert_eq!(map_legacy_size(px), TextRole::Body, "{px}");
    }
    for px in [14.5, 15.0, 16.0, 16.5] {
        assert_eq!(map_legacy_size(px), TextRole::Title, "{px}");
    }
    for px in [17.0, 18.0, 21.0, 22.0] {
        assert_eq!(map_legacy_size(px), TextRole::Heading, "{px}");
    }
}

#[test]
fn count_pills_fit_three_digit_labels() {
    assert!((BADGE_PILL_HEIGHT - 18.0).abs() < f32::EPSILON);
    assert!((badge_pill_width(0.0) - BADGE_PILL_MIN_WIDTH).abs() < f32::EPSILON);
    assert!((badge_pill_width(6.0) - BADGE_PILL_MIN_WIDTH).abs() < f32::EPSILON);
    let wide = 19.5;
    assert!(badge_pill_width(wide) >= wide + 10.0);
    assert!(badge_pill_width(-3.0) >= BADGE_PILL_MIN_WIDTH);
}

#[test]
fn count_labels_cap_with_a_plus_sign() {
    assert_eq!(badge_count_label(0, 99), "0");
    assert_eq!(badge_count_label(7, 9), "7");
    assert_eq!(badge_count_label(9, 9), "9");
    assert_eq!(badge_count_label(10, 9), "9+");
    assert_eq!(badge_count_label(99, 99), "99");
    assert_eq!(badge_count_label(1234, 99), "99+");
}
