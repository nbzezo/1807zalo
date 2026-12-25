#[path = "../src/ui_core/note_board.rs"]
mod note_board;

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
fn board_switch_guard_and_close_control_follow_scroll_content() {
    let source = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    assert!(source.contains("let board_enabled = !self.notes_ui.editor_open || !controls::pane_modal(ctx);"));
    assert!(source.contains("board_enabled && self.notes_ui.message_import.is_none() && !self.account_switch_in_flight"));
    let editor = source
        .split("fn render_note_editor(")
        .nth(1)
        .unwrap_or_default();
    // The floating window's toolbar and Đóng button sit under the scrolling body.
    let close = editor.find("controls::secondary_button(ui, pal, \"Đóng\", true)");
    let scroll = editor.find("egui::ScrollArea::vertical()");
    assert!(close.is_some_and(|close| scroll.is_some_and(|scroll| scroll < close)));
    assert!(editor.contains("let open = !pane.closed;"));
    assert!(editor.contains("let pressed = pane.shown &&"));
}

#[test]
fn reopened_previews_use_worker_and_check_owner_nonce_and_live_attachment() {
    let ui = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    let worker = include_str!("../src/app_core/worker.rs").replace("\r\n", "\n");
    let accept = ui
        .split("pub(super) fn accept_note_previews(")
        .nth(1)
        .unwrap_or_default()
        .split("pub(super) fn accept_note_attachments(")
        .next()
        .unwrap_or_default();
    for guard in [
        "!self.is_logged_in",
        "self.account_switch_in_flight",
        "self.user_uin != account",
        "!self.notes_ui.editor_open",
        "self.notes_ui.editor_nonce != nonce",
        "relative_path == &relative",
    ] {
        assert!(accept.contains(guard), "missing preview guard: {guard}");
    }
    let editor = ui
        .split("fn render_note_editor(")
        .nth(1)
        .unwrap_or_default();
    assert!(editor.contains("WorkerCmd::LoadNotePreviews"));
    assert!(!editor.contains("prepare_one("));
    assert!(!accept.contains("add_attachment("));
    assert!(!accept.contains("discard_files("));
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
    let labels = editor.find("controls::icon_popover(ui, pal, lucide::TAG, \"Nhãn\"");
    let scroll = editor.find("egui::ScrollArea::vertical()");
    assert!(labels.is_some_and(|labels| scroll.is_some_and(|scroll| scroll < labels)));
}

#[test]
fn file_input_routes_to_note_worker_and_keeps_plain_text_paste() {
    let ui = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    let handler = ui
        .split("fn handle_note_file_input(")
        .nth(1)
        .unwrap_or_default()
        .split("fn render_note_editor(")
        .next()
        .unwrap_or_default();
    assert!(handler.contains("i.raw.dropped_files"));
    assert!(handler.contains("attachments::read_clipboard_file_list()"));
    assert!(handler.contains("WorkerCmd::PickNoteAttachments"));
    assert!(!handler.contains("PrepareAttachments"));
    assert!(!handler.contains("queue_attachments"));
    let empty = handler.rfind("if paths.is_empty()");
    let consume = handler.find("egui::Event::Paste(_)");
    assert!(empty.is_some_and(|empty| consume.is_some_and(|consume| empty < consume)));
    assert!(handler.contains(".is_ok()"));
}

#[test]
fn bitmap_paste_decodes_on_worker_and_only_cleans_generated_temporary() {
    let ui = include_str!("../src/gui/personal_notes.rs");
    let worker = include_str!("../src/app_core/worker.rs");
    let desktop = include_str!("../src/app_core/desktop.rs");
    assert!(ui.contains("paste && paths.is_empty() && clipboard_has_image()"));
    assert!(!ui.contains("read_clipboard_image_to_png("));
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
    let ui = include_str!("../src/gui/personal_notes.rs");
    assert!(ui.contains("!self.notes_ui.previews_requested && !self.notes_ui.previews_loading"));
    assert!(ui.contains("\"Tải lại ảnh xem trước\", !self.notes_ui.previews_loading)"));
    assert!(ui.contains("MAX_PREVIEWS.saturating_sub(self.notes_ui.previews.len())"));
    assert!(ui.contains("self.notes_ui.previews.len() < crate::note_image::MAX_PREVIEWS"));
    let worker = include_str!("../src/app_core/worker.rs");
    assert!(worker.contains("permit.previews(paths,"));
    assert!(include_str!("../src/note_image_work.rs").contains("paths.into_iter().take(crate::note_image::MAX_PREVIEWS)"));
}

#[test]
fn preview_retry_errors_do_not_replace_attachment_errors() {
    let ui = include_str!("../src/gui/personal_notes.rs");
    let accept = ui.split("pub(super) fn accept_note_previews(").nth(1)
        .and_then(|s| s.split("pub(super) fn accept_note_attachments(").next())
        .unwrap_or_default();
    assert!(accept.contains("self.notes_ui.preview_error = if failed"));
    assert!(accept.contains("String::new()"));
    assert!(!accept.contains("file_error"));
    assert!(ui.contains("controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.preview_error, None)"));
    assert!(ui.contains("self.notes_ui.preview_error.clear()"));
}
