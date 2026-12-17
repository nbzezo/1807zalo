//! Bounded local image decoding for the notes viewer. Call off the UI thread.
use std::io::Read;
use std::path::Path;

/// Decode an account-owned copy, retaining at most a 2048px image for display.
pub fn decode(accounts: &Path, account: &str, relative: &str) -> anyhow::Result<image::RgbaImage> {
    decode_sized(accounts, account, relative, 2048)
}

/// Maximum retained thumbnails per editor (at most 1.5 MiB of RGBA pixels).
pub const MAX_PREVIEWS: usize = 24;

/// Decode a thumbnail using the same input and decoder limits as the viewer.
pub fn thumbnail(
    accounts: &Path,
    account: &str,
    relative: &str,
) -> anyhow::Result<image::RgbaImage> {
    decode_sized(accounts, account, relative, 128)
}

fn decode_sized(
    accounts: &Path,
    account: &str,
    relative: &str,
    edge: u32,
) -> anyhow::Result<image::RgbaImage> {
    let path = crate::note_files::NoteFiles::new(accounts, account)?.resolve(relative)?;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(32 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() <= 32 * 1024 * 1024,
        "Ảnh vượt quá giới hạn 32 MB."
    );
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode()?.thumbnail(edge, edge).to_rgba8())
}
