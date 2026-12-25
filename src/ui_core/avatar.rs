//! Avatars: the disc color and initials of a name without a photo, and the group picture made of
//! members' photos.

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

/// Address of a photo to load, or `None` when the initials are drawn.
pub fn photo_url(url: Option<&str>) -> Option<&str> {
    let stock = |url: &str| url.ends_with("/default") || url.contains("default_avatar") || url.contains("avatar_default");
    url.map(str::trim).filter(|url| (url.starts_with("http://") || url.starts_with("https://")) && !stock(url))
}

/// Group picture made of members, stored as `multi:<total>;<name>|<url>;…`.
pub struct GroupPicture {
    pub members: Vec<(String, String)>,
    total: usize,
}

/// Where the parts of a [`GroupPicture`] go.
pub struct GroupLayout {
    /// Radius of one part.
    pub radius: f32,
    /// Members in the order they are drawn, by place in `members`, with their distance from the
    /// middle of the picture.
    pub members: Vec<(usize, (f32, f32))>,
    /// Text and place of the disc that counts the members left out. Drawn first.
    pub more: Option<(String, (f32, f32))>,
}

impl GroupPicture {
    /// `None` when the group has a photo of its own, or no member has one.
    pub fn parse(url: Option<&str>) -> Option<Self> {
        let raw = url?.trim().strip_prefix("multi:")?;
        let mut total = 0;
        let mut members = Vec::new();
        for (index, part) in raw.split(';').enumerate() {
            match part.split_once('|') {
                Some((name, url)) => members.push((name.trim().to_owned(), url.trim().to_owned())),
                None if index == 0 => total = part.trim().parse().unwrap_or(0),
                None if !part.trim().is_empty() => members.push((part.trim().to_owned(), String::new())),
                None => {}
            }
        }
        let total = total.max(members.len());
        members.iter().any(|(_, url)| !url.is_empty()).then_some(Self { members, total })
    }

    /// Places in a picture of `radius`: two members on a diagonal, three in a triangle, else a
    /// square whose last corner counts the rest of a larger group.
    pub fn layout(&self, radius: f32) -> GroupLayout {
        let at = |x: f32, y: f32| (radius * x, radius * y);
        let shown = self.members.len().min(4);
        let (part, members, more) = if shown == 2 {
            (0.46, vec![(1, at(0.25, -0.25)), (0, at(-0.25, 0.25))], None)
        } else if shown == 3 && self.total <= 3 {
            (0.42, vec![(2, at(0.38, 0.34)), (1, at(-0.38, 0.34)), (0, at(0.0, -0.40))], None)
        } else {
            let corner = at(0.38, 0.38);
            let more = (self.total > 4)
                .then(|| if self.total > 99 { "99+".to_owned() } else { format!("+{}", self.total.saturating_sub(3)) });
            let mut members = vec![(3, corner), (2, at(-0.38, 0.38)), (1, at(0.38, -0.38)), (0, at(-0.38, -0.38))];
            members.retain(|(index, _)| *index < shown && (*index < 3 || more.is_none()));
            (0.38, members, more.map(|text| (text, corner)))
        };
        GroupLayout { radius: radius * part, members, more }
    }
}
