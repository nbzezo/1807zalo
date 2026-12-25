//! Letter avatars: the disc color and the initials drawn for a name without a photo.

use super::tokens::Rgb;

const COLORS: [Rgb; 8] = [
    [64, 120, 192],
    [56, 148, 160],
    [152, 88, 178],
    [190, 80, 70],
    [184, 118, 62],
    [98, 148, 72],
    [82, 116, 196],
    [72, 138, 182],
];

/// Discs smaller than this radius have room for one letter only.
const TWO_LETTER_RADIUS: f32 = 15.5;

/// Disc color of a contact or group; the same name always gets the same color.
pub fn color(name: &str, is_group: bool) -> Rgb {
    let seed: usize = if is_group { 3 } else { 0 };
    let hash = name.bytes().fold(seed, |hash, b| hash.wrapping_mul(31).wrapping_add(usize::from(b)));
    COLORS[hash % COLORS.len()]
}

/// Up to two uppercase initials of a display name ("Nguyễn An" gives "NA", "Hoang" gives "H").
pub fn initials(name: &str) -> String {
    let name = crate::text_norm::nfc(name);
    let words: Vec<&str> = name
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    let first_letter = |word: &str| word.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    match words.as_slice() {
        [] => "Z".to_owned(),
        [only] => first_letter(only),
        [first, .., last] => format!("{}{}", first_letter(first), first_letter(last)),
    }
}

/// Text on a disc of `radius` points.
pub fn label(name: &str, radius: f32) -> String {
    if radius >= TWO_LETTER_RADIUS {
        return initials(name);
    }
    let first = name.trim_matches(|c: char| !c.is_alphanumeric()).chars().next();
    first.unwrap_or('Z').to_uppercase().to_string()
}

/// Font size of [`label`], in points.
pub fn label_size(radius: f32) -> f32 {
    (radius * 0.76).max(8.5)
}
