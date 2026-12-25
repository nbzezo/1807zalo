//! Shape of a chat bubble.

/// macOS-style cluster corners: 18pt everywhere, with a tight 6pt corner on the sender's side at
/// the bubble foot, and at the head too when the bubble continues a cluster. Clockwise from the
/// top left.
pub fn cluster_corners(outgoing: bool, continues_cluster: bool) -> [u8; 4] {
    const R: u8 = 18;
    const TIGHT: u8 = 6;
    let head = if continues_cluster { TIGHT } else { R };
    if outgoing {
        [R, head, TIGHT, R]
    } else {
        [head, R, R, TIGHT]
    }
}
