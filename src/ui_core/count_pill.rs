//! Shape and wording of the count pills on chats, tabs and folders.

/// Height of an unread / reaction count pill.
pub const BADGE_PILL_HEIGHT: f32 = 18.0;
/// Narrowest count pill; a single digit renders as a circle of this diameter.
pub const BADGE_PILL_MIN_WIDTH: f32 = 18.0;
/// Horizontal padding on each side of the count inside a pill.
pub const BADGE_PILL_PAD_X: f32 = 5.0;

/// Width of a count pill whose label measures `label_w` points, so "99+" never clips.
pub fn badge_pill_width(label_w: f32) -> f32 {
    (label_w.max(0.0) + 2.0 * BADGE_PILL_PAD_X).max(BADGE_PILL_MIN_WIDTH)
}

/// Count label for a badge: the number itself, or `"{cap}+"` once it exceeds `cap`.
pub fn badge_count_label(count: usize, cap: usize) -> String {
    if count > cap {
        format!("{cap}+")
    } else {
        count.to_string()
    }
}
