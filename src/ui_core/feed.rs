//! Sizes of the feed page.

/// Width the list of friends asks for beside the posts.
pub const FRIENDS_WIDTH: f32 = 292.0;
/// Widest the column of posts gets.
pub const COLUMN_WIDTH: f32 = 680.0;
/// Height of the picture above a profile.
pub const COVER_HEIGHT: f32 = 180.0;
/// Side of a photo in the photos of the account.
pub const TILE: f32 = 130.0;
/// Photos of a post that are shown.
pub const MAX_PHOTOS: usize = 6;
/// Space between the photos of a post.
pub const PHOTO_GAP: f32 = 6.0;
/// Room for the height of a post's only photo.
pub const PHOTO_HEIGHT: f32 = 420.0;

/// Margin beside the column of posts on a page `width` wide.
pub fn column_margin(width: f32) -> f32 {
    if width < 520.0 {
        10.0
    } else {
        24.0
    }
}

/// Whether buttons in a column of posts `width` wide show only their icon.
pub fn is_narrow_column(width: f32) -> bool {
    width < 460.0
}

/// Size of a post's only photo within `max`, keeping its shape. `loaded` is the size of the photo in
/// pixels and `stated` what the server says it is.
pub fn single_photo_size(loaded: Option<[f32; 2]>, stated: [u32; 2], max: [f32; 2]) -> [f32; 2] {
    let max = max.map(|side| if side.is_finite() && side > 1.0 { side } else { 420.0 });
    let loaded = loaded.filter(|size| size.iter().all(|side| side.is_finite() && *side > 2.0));
    let stated = stated.iter().all(|side| *side > 0).then(|| stated.map(|side| side as f32));
    let Some([width, height]) = loaded.or(stated) else {
        return [max[0].min(360.0), max[1].min(240.0)];
    };
    let scale = (max[0] / width).min(max[1] / height).min(2.0);
    [(width * scale).max(1.0), (height * scale).max(1.0)]
}

/// Photos beside each other when a post has `count` of them: 2 or 4 sit two wide, others three.
pub fn photo_columns(count: usize) -> usize {
    match count {
        0..=2 | 4 => 2,
        _ => 3,
    }
}

/// Size of each of `count` photos in a post `width` wide.
pub fn photo_tile(count: usize, width: f32) -> [f32; 2] {
    let columns = photo_columns(count);
    let width = if width.is_finite() { width.max(96.0) } else { 420.0 };
    let side = ((width - PHOTO_GAP * (columns as f32 - 1.0)) / columns as f32).max(96.0);
    [side, if columns == 2 { (side * 0.78).min(260.0) } else { side }]
}
