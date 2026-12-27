use zalo_rust::ui_core::note_board;

#[test]
fn pages_cover_large_board_once_and_recover_after_filtering() {
    let count: usize = 10_003;
    let mut indices = Vec::new();
    for mut page in 0..count.div_ceil(note_board::PAGE_SIZE) {
        let range = note_board::page_range(&mut page, count);
        assert!(range.len() <= note_board::PAGE_SIZE);
        indices.extend(range);
    }
    assert_eq!(indices, (0..count).collect::<Vec<_>>());
    let mut page = usize::MAX;
    assert_eq!(note_board::page_range(&mut page, count), 9_984..10_003);
    assert_eq!(note_board::page_range(&mut page, 2), 0..2);
    assert_eq!(page, 0);
    assert_eq!(note_board::page_range(&mut page, 0), 0..0);
    assert_eq!(note_board::page_range(&mut page, 48), 0..48);
}

#[test]
fn previews_bound_long_unicode_without_changing_original() {
    let original = "Ghi chú tiếng Việt ".repeat(10_000);
    let preview = note_board::preview(&original, 100);
    assert_eq!(preview.chars().count(), 101);
    assert!(preview.ends_with('…'));
    assert!(original.starts_with(preview.trim_end_matches('…')));
    assert_eq!(note_board::preview("Nhãn", 4), "Nhãn");
    assert_eq!(note_board::preview("", 4), "");
    assert_eq!(note_board::preview("Nhãn", 0), "…");
}

#[test]
fn reopened_previews_use_worker_and_the_model_decides_which_to_keep() {
    let worker = include_str!("../src/app_core/worker.rs").replace("\r\n", "\n");
    let load = worker
        .split("WorkerCmd::LoadNotePreviews { task, permit, account, nonce, paths } => {")
        .nth(1)
        .unwrap_or_default()
        .split("WorkerCmd::PickNoteAttachments")
        .next()
        .unwrap_or_default();
    assert!(load.contains("permit.run"));
    assert!(load.contains("crate::note_image::thumbnail"));
    assert!(load.contains("gui_tx_clone.send(GuiEvent::"));
}

#[test]
fn bitmap_paste_decodes_on_worker_and_only_cleans_generated_temporary() {
    let worker = include_str!("../src/app_core/worker.rs");
    let desktop = include_str!("../src/app_core/desktop.rs");
    let pick = worker
        .split(
            "WorkerCmd::PickNoteAttachments { task, account, nonce, mode, paths, clipboard_image } => {",
        )
        .nth(1)
        .unwrap_or_default()
        .split("WorkerCmd::PickAttachments")
        .next()
        .unwrap_or_default();
    let spawn = pick.find("spawn_blocking");
    let decode = pick.find("read_clipboard_image_to_png(&account)");
    assert!(spawn.is_some_and(|s| decode.is_some_and(|d| s < d)));
    assert!(pick.contains("if let Some(path) = temporary"));
    assert!(pick.contains("std::fs::remove_file(path)"));
    assert!(!pick.contains("remove_file(&path)"));
    assert!(desktop.contains("clipboard_image_file::write_new_png(&path, &rgba)"));
}

#[test]
fn preview_requests_and_retained_textures_are_bounded() {
    let worker = include_str!("../src/app_core/worker.rs");
    assert!(worker.contains("permit.previews(paths,"));
    assert!(include_str!("../src/note_image_work.rs").contains("paths.into_iter().take(crate::note_image::MAX_PREVIEWS)"));
}
