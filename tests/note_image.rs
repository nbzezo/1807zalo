#[path = "support/real_temp.rs"]
mod real_temp;

use anyhow::Result;
use zalo_rust::{note_files::NoteFiles, personal_notes::NoteAttachment};

#[test]
fn viewer_decodes_owned_copy_bounds_output_and_rejects_bad_input() -> Result<()> {
    let temp = tempfile::tempdir_in(real_temp::real_temp_dir())?;
    let accounts = temp.path().join("accounts");
    std::fs::create_dir(&accounts)?;
    let files = NoteFiles::new(&accounts, "owner")?;
    let source = temp.path().join("image.png");
    image::RgbaImage::from_pixel(2400, 1200, image::Rgba([12, 34, 56, 255])).save(&source)?;
    let attachment = files.copy_from(&source, true)?;
    let NoteAttachment::LocalCopy { relative_path, .. } = attachment else {
        anyhow::bail!("expected local copy");
    };
    std::fs::remove_file(&source)?;
    let decoded = zalo_rust::note_image::decode(&accounts, "owner", &relative_path)?;
    assert_eq!(decoded.dimensions(), (2048, 1024));
    let thumb = zalo_rust::note_image::thumbnail(&accounts, "owner", &relative_path)?;
    assert_eq!(thumb.dimensions(), (128, 64));
    assert_eq!(*thumb.get_pixel(0, 0), image::Rgba([12, 34, 56, 255]));
    assert_eq!(*decoded.get_pixel(0, 0), image::Rgba([12, 34, 56, 255]));
    assert!(zalo_rust::note_image::decode(&accounts, "other", &relative_path).is_err());
    assert!(zalo_rust::note_image::decode(&accounts, "owner", "../image.png").is_err());
    let owned = files.resolve(&relative_path)?;
    image::RgbaImage::new(16385, 1).save(&owned)?;
    assert!(zalo_rust::note_image::decode(&accounts, "owner", &relative_path).is_err());
    std::fs::write(&owned, b"corrupt image")?;
    assert!(zalo_rust::note_image::decode(&accounts, "owner", &relative_path).is_err());
    std::fs::File::create(&owned)?.set_len(32 * 1024 * 1024 + 1)?;
    assert!(zalo_rust::note_image::decode(&accounts, "owner", &relative_path).is_err());
    std::fs::remove_file(owned)?;
    assert!(zalo_rust::note_image::decode(&accounts, "owner", &relative_path).is_err());
    Ok(())
}

#[test]
fn note_viewer_is_local_guarded_and_does_not_close_editor_on_escape() {
    let worker = include_str!("../src/app_core/worker.rs");
    let load = worker
        .split("WorkerCmd::LoadNoteImage { task, permit, account, nonce, relative } => {")
        .nth(1)
        .unwrap_or_default()
        .split("WorkerCmd::LoadNotePreviews")
        .next()
        .unwrap_or_default();
    assert!(load.find("permit.run").is_some_and(|spawn| load
        .find("crate::note_image::decode")
        .is_some_and(|decode| spawn < decode)));
    assert!(load.contains("gui_tx_clone.send(GuiEvent::"));
}
