use anyhow::Result;
use zalo_rust::{note_files::NoteFiles, personal_notes::NoteAttachment};

#[test]
fn viewer_decodes_owned_copy_bounds_output_and_rejects_bad_input() -> Result<()> {
    let temp = tempfile::tempdir()?;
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
    let ui = include_str!("../src/gui/personal_notes.rs");
    let accept = ui
        .split("pub(super) fn accept_note_image(")
        .nth(1)
        .unwrap_or_default()
        .split("fn clear_note_image")
        .next()
        .unwrap_or_default();
    // Owner, nonce and attachment are checked by the model: `tests/notes_model.rs`,
    // `an_opened_image_is_shown_only_in_the_note_it_was_asked_for`.
    assert!(accept.contains("let viewer = self.note_viewer();"));
    assert!(accept.contains(".image_came(&viewer, &account, nonce, &relative, image.is_some())"));
    assert!(ui.contains("ready: self.is_logged_in && !self.account_switch_in_flight, locked: self.lock.locked"));
    assert!(accept.contains("gallery: vec![GalleryPhoto"));
    assert!(accept.contains("full_url: String::new()"));
    assert!(!accept.contains("request_hd_texture"));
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
    let editor = ui
        .split("fn render_note_editor(")
        .nth(1)
        .unwrap_or_default();
    assert!(
        editor.find("self.notes_ui.image_view.clone()")
            < editor.find("self.handle_note_file_input(ctx)")
    );
    assert!(editor.contains("m.request_focus(focus)"));
    let workspace = include_str!("../src/gui/workspace.rs");
    assert!(workspace.contains("self.render_personal_notes(root, pal);\n            self.render_image_viewer_modal(ctx, pal);")
        || workspace.contains("self.render_personal_notes(root, pal);\r\n            self.render_image_viewer_modal(ctx, pal);"));
}
