//! Exclusive PNG creation for clipboard-owned temporary files.
use std::path::Path;

pub fn write_new_png(path: &Path, rgba: &image::RgbaImage) -> std::io::Result<()> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let result = image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(file),
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
        image::ExtendedColorType::Rgba8,
    );
    if let Err(error) = result {
        let _ = std::fs::remove_file(path);
        return Err(std::io::Error::other(error));
    }
    Ok(())
}
