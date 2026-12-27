//! P9c: one `page` value replaces the five page flags, one overlay stack owns the Esc key in the
//! main window, and the carry-over fixes from the P9 branch (undo toast never dropped, real
//! errors as error toasts, pending settings flushed on exit and account switch).

use zalo_rust::chat::{cloud_thread_position, Thread};
use zalo_rust::ui_core::overlay::{Overlay, OverlayStack};
use zalo_rust::ui_core::toast::{ToastKind, ToastQueue};

fn src(path: &str) -> String {
    std::fs::read_to_string(path).expect("read source").replace("\r\n", "\n")
}

/// Body of the first `fn name(` in `text`, up to its closing line at four-space indent.
fn body<'a>(text: &'a str, name: &str) -> &'a str {
    let start = text.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("missing fn {name}"));
    let rest = &text[start..];
    &rest[..rest.find("\n    }\n").map_or(rest.len(), |e| e + 6)]
}

// ---------- Overlay stack ----------

#[test]
fn esc_goes_to_the_overlay_opened_last() {
    let mut stack = OverlayStack::default();
    assert_eq!(stack.top(), None);
    stack.sync(&[Overlay::ImageViewer]);
    stack.sync(&[Overlay::ImageViewer, Overlay::Settings]);
    assert_eq!(stack.top(), Some(Overlay::Settings));
    stack.sync(&[Overlay::ImageViewer]);
    assert_eq!(stack.top(), Some(Overlay::ImageViewer));
}

#[test]
fn render_order_does_not_decide_the_top() {
    let mut stack = OverlayStack::default();
    stack.sync(&[Overlay::Settings]);
    // The image viewer opens later but is listed first (it is drawn earlier in the frame).
    stack.sync(&[Overlay::ImageViewer, Overlay::Settings]);
    assert_eq!(stack.top(), Some(Overlay::ImageViewer));
    assert_eq!(stack.order(), &[Overlay::Settings, Overlay::ImageViewer]);
}

#[test]
fn overlays_opened_in_the_same_frame_follow_the_given_order_and_reopen_moves_to_top() {
    let mut stack = OverlayStack::default();
    stack.sync(&[Overlay::ProfileMenu, Overlay::LogoutConfirm]);
    assert_eq!(stack.top(), Some(Overlay::LogoutConfirm));
    stack.sync(&[Overlay::ProfileMenu]);
    stack.sync(&[Overlay::ProfileMenu, Overlay::LogoutConfirm]);
    assert_eq!(stack.top(), Some(Overlay::LogoutConfirm));
    stack.sync(&[]);
    assert!(stack.is_empty());
}

#[test]
fn opening_twice_keeps_the_place_and_closing_reveals_the_one_below() {
    let mut stack = OverlayStack::default();
    stack.open(Overlay::Settings);
    stack.open(Overlay::ShortcutSheet);
    stack.open(Overlay::Settings);
    assert_eq!(stack.order(), [Overlay::Settings, Overlay::ShortcutSheet]);
    stack.close(Overlay::ShortcutSheet);
    assert_eq!(stack.top(), Some(Overlay::Settings));
    assert!(!stack.contains(Overlay::ShortcutSheet));
}

#[test]
fn duplicate_entries_are_kept_once() {
    let mut stack = OverlayStack::default();
    stack.sync(&[Overlay::Forward, Overlay::Forward]);
    assert_eq!(stack.order(), &[Overlay::Forward]);
}

/// Main-window dialogs whose own Esc check moved into the overlay stack.
const MOVED: [(&str, &str); 18] = [
    ("src/gui/modals.rs", "render_profile_popover"),
    ("src/gui/modals.rs", "render_sync_popover"),
    ("src/gui/modals.rs", "render_phone_lookup_modal"),
    ("src/gui/modals.rs", "render_settings_modal"),
    ("src/gui/modals.rs", "render_hidden_pin_modal"),
    ("src/gui/modals.rs", "render_schedule_modal"),
    ("src/gui/modals.rs", "render_doc_viewer_modal"),
    ("src/gui/modals.rs", "render_logout_confirm"),
    ("src/gui/modals.rs", "render_forward_dialog"),
    ("src/gui/modals.rs", "render_mention_profile_sheet"),
    ("src/gui/map_pane.rs", "render_map_pane"),
    ("src/gui/stickers.rs", "render_sticker_picker_popover"),
    ("src/gui/workspace.rs", "render_pending_delete_thread_confirm"),
    ("src/gui/workspace.rs", "render_pending_clear_history_confirm"),
    ("src/gui/workspace.rs", "removal_question"),
    ("src/gui/workspace.rs", "render_pending_leave_group_confirm"),
    ("src/gui/workspace.rs", "render_shortcut_sheet"),
    ("src/gui/personal_tasks.rs", "render_task_capture"),
];

#[test]
fn moved_dialogs_no_longer_read_esc_themselves() {
    let mut left = Vec::new();
    for (path, name) in MOVED {
        let text = src(path);
        if body(&text, name).contains("Key::Escape") {
            left.push(format!("{path}: {name}"));
        }
    }
    if src("src/gui/shared_labels.rs").contains("Key::Escape") {
        left.push("src/gui/shared_labels.rs".into());
    }
    let modals = src("src/gui/modals.rs");
    let viewer = body(&modals, "render_image_viewer_modal");
    let viewer = &viewer[..viewer.find("let mut open_print_from_shortcut").expect("viewer marker")];
    if viewer.contains("Key::Escape") {
        left.push("render_image_viewer_modal".into());
    }
    let ws = src("src/gui/workspace.rs");
    if body(&ws, "info_drawer_frame").contains("Key::Escape") {
        left.push("info_drawer_frame".into());
    }
    let nav = body(&ws, "handle_navigation_shortcuts");
    if nav.contains("Modifiers::NONE, Key::Escape),") {
        left.push("quick switch Esc in handle_navigation_shortcuts".into());
    }
    if body(&ws, "shortcut_sheet_owns_task_keys").contains("Key::Escape") {
        left.push("shortcut_sheet_owns_task_keys".into());
    }
    assert!(left.is_empty(), "still reading Esc: {left:?}");
}

#[test]
fn one_handler_runs_before_the_shortcuts_and_closes_the_top_overlay() {
    let gui = src("src/gui.rs");
    let esc = gui.find("self.handle_overlay_escape(ctx);").expect("handler wired");
    let nav = gui.find("self.handle_navigation_shortcuts(ctx);").expect("shortcuts");
    assert!(esc < nav, "Esc must be resolved before the shortcuts");
    let ws = src("src/gui/workspace.rs");
    let handler = body(&ws, "handle_overlay_escape");
    assert!(handler.contains("self.overlays.sync(&open)"));
    assert!(handler.contains("self.overlays.top()"));
    assert!(handler.contains("consume_key(egui::Modifiers::NONE, Key::Escape)"));
    assert!(handler.contains("Popup::is_any_open(ctx)"), "egui popups keep their own Esc");
    assert!(handler.contains("self.ime_active"));
    let close = body(&ws, "close_overlay");
    for variant in ["Settings", "ImageViewer", "QuickSwitch", "LabelManager", "TaskCapture", "InfoDrawer"] {
        assert!(close.contains(&format!("Overlay::{variant}")), "{variant} has no close path");
    }
    let nav = body(&ws, "handle_navigation_shortcuts");
    assert!(nav.contains("let digits_allowed = self.overlays.allow_pages()"));
}

// ---------- Page value ----------

#[test]
fn page_flags_are_replaced_by_one_page_value() {
    let gui = src("src/gui.rs");
    for field in ["    feed_modal_open: bool,", "    contacts_view_open: bool,", "    nav_cloud_active: bool,"] {
        assert!(!gui.contains(field), "{field} should be folded into `page`");
    }
    assert!(gui.contains("    page: navigation::Page,"));
    let mut left = Vec::new();
    for path in [
        "src/gui.rs",
        "src/gui/workspace.rs",
        "src/gui/modals.rs",
        "src/gui/personal_notes.rs",
        "src/gui/personal_tasks.rs",
        "src/gui/personal_task_editor.rs",
        "src/gui/note_stickies.rs",
        "src/ui_core/navigation.rs",
    ] {
        let text = src(path);
        for needle in ["tasks_ui.open", "notes_ui.open", "feed_modal_open", "contacts_view_open", "nav_cloud_active", "PageFlags"] {
            let whole = text.match_indices(needle).any(|(at, _)| {
                !text[at + needle.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
            });
            if whole {
                left.push(format!("{path}: {needle}"));
            }
        }
    }
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn page_changes_run_the_leave_guards() {
    let gui = src("src/gui.rs");
    let enter = body(&gui, "enter_page");
    let flush = enter.find("if !self.flush_personal_note() {").expect("note guard");
    let task = enter.find("self.page == Page::Tasks && !self.guard_task_editor(false)").expect("task guard");
    let set = enter.find("self.page = page;").expect("page set");
    assert!(flush < set && task < set);
    let ws = src("src/gui/workspace.rs");
    for name in ["nav_open_messages", "nav_open_cloud", "nav_open_feed", "nav_toggle_contacts"] {
        assert!(body(&ws, name).contains("self.enter_page("), "{name} skips the guards");
    }
    let modals = src("src/gui/modals.rs");
    assert!(!modals.contains("self.page = Page::Feed;"), "open the feed through enter_page");
    assert!(!ws.contains("self.page = Page::Feed;"), "open the feed through enter_page");
}

#[test]
fn closing_the_note_import_returns_to_the_previous_page() {
    let notes = src("src/gui/personal_notes.rs");
    assert!(notes.contains("begin_import(import, initial_text, targets, self.page)"));
    assert!(notes.contains("self.page = pending.previous_page;"));
}

#[test]
fn cloud_is_found_by_send2me_id_only() {
    let fake = Thread { id: "111".into(), name: "Cloud của tôi".into(), ..Thread::default() };
    let real = Thread { id: "999".into(), name: "My Documents".into(), ..Thread::default() };
    let group = Thread { id: "999".into(), name: "x".into(), is_group: true, ..Thread::default() };
    let threads = vec![group, fake, real];
    assert_eq!(cloud_thread_position(&threads, "999"), Some(2));
    assert_eq!(cloud_thread_position(&threads, ""), None);
    assert_eq!(cloud_thread_position(&threads, "404"), None);
    let ws = src("src/gui/workspace.rs");
    assert!(body(&ws, "nav_open_cloud").contains("cloud_thread_position("));
    assert!(!ws.contains("fn cloud_thread_index("));
}

// ---------- Carry-over fixes ----------

#[test]
fn undo_toast_is_shown_even_when_three_errors_are_pinned() {
    let mut q: ToastQueue<&'static str> = ToastQueue::default();
    for i in 0..3 {
        q.push(format!("e{i}"), ToastKind::Error, None, 0.0);
    }
    assert!(q.push("info", ToastKind::Info, None, 0.0).is_none());
    assert!(q.push_urgent("Đã lưu trữ", ToastKind::Info, Some("undo"), 0.0).is_some());
    let texts: Vec<&str> = q.entries().iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, vec!["e1", "e2", "Đã lưu trữ"]);
    let gui = src("src/gui.rs");
    assert!(body(&gui, "show_toast_with_undo").contains("Some(ToastAction::Undo(undo)), true);"));
    assert!(body(&gui, "push_toast_with").contains("self.toasts.push_urgent("));
}

#[test]
fn real_failures_are_error_toasts() {
    let ws = src("src/gui/workspace.rs");
    let modals = src("src/gui/modals.rs");
    for (text, needle) in [
        (&ws, "self.show_error_toast(format!(\"Không thu được: {e}\"), None);"),
        (&ws, "self.show_error_toast(\"Không gửi được thoại: kênh worker đã đóng\", None);"),
        (&ws, "self.show_error_toast(\"Không gửi được thoại: worker chưa sẵn sàng\", None);"),
        (&ws, "self.show_error_toast(format!(\"Không gửi được thoại: {e}\"), None);"),
        (&modals, "self.show_error_toast(format!(\"Lỗi: {e}\"), None);"),
        (&modals, "\"Không thể xóa hết dữ liệu tài khoản: {e}\""),
    ] {
        assert!(text.contains(needle), "{needle}");
    }
}

#[test]
fn pending_settings_are_written_on_exit_and_account_switch() {
    let gui = src("src/gui.rs");
    assert!(body(&gui, "on_exit").contains("self.flush_pending_settings();"));
    assert!(body(&gui, "queue_switch").contains("self.flush_pending_settings();"));
}

#[test]
fn a_later_error_pushes_out_an_older_info_before_the_undo_toast() {
    let mut q: ToastQueue<&'static str> = ToastQueue::default();
    q.push_urgent("Đã lưu trữ", ToastKind::Info, Some("undo"), 0.0);
    q.push("info", ToastKind::Info, None, 0.0);
    q.push("e0", ToastKind::Error, None, 0.0);
    q.push("e1", ToastKind::Error, None, 0.0);
    let texts: Vec<&str> = q.entries().iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, vec!["Đã lưu trữ", "e0", "e1"]);
}

#[test]
fn chat_only_overlays_do_not_hold_esc_on_other_pages_and_self_managed_windows_keep_it() {
    let ws = src("src/gui/workspace.rs");
    let open = body(&ws, "open_overlays");
    assert!(open.contains("(on_chat && self.thread_info.covers_chat()"));
    assert!(open.contains("(on_chat && self.stickers.open"));
    let handler = body(&ws, "handle_overlay_escape");
    assert!(handler.contains("self.app_lock_setup_open(ctx) || self.updates.notes_open || self.updates.open"));
    let current = body(&ws, "current_page");
    assert!(current.contains("self.page == Page::Cloud && !self.cloud_nav_selected()"));
}

#[test]
fn small_windows_beside_the_page_leave_its_keys_alone() {
    let mut stack = OverlayStack::default();
    assert!(stack.allow_pages());
    stack.open(Overlay::Reactions);
    stack.open(Overlay::EditHistory);
    assert!(stack.allow_pages());
    stack.open(Overlay::Forward);
    assert!(!stack.allow_pages());
}
