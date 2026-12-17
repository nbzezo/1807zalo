use zalo_rust::clipboard_image_file::write_new_png;

#[test]
fn png_round_trip_and_existing_source_is_never_overwritten(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("clipboard.png");
    let rgba = image::RgbaImage::from_pixel(3, 2, image::Rgba([12, 34, 56, 255]));
    write_new_png(&path, &rgba)?;
    assert_eq!(image::open(&path)?.to_rgba8(), rgba);
    let before = std::fs::read(&path)?;
    assert_eq!(
        write_new_png(&path, &rgba).err().map(|e| e.kind()),
        Some(std::io::ErrorKind::AlreadyExists)
    );
    assert_eq!(std::fs::read(&path)?, before);
    assert!(write_new_png(&dir.path().join("missing").join("image.png"), &rgba).is_err());
    Ok(())
}
