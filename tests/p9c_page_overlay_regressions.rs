//! P9c: one `page` value replaces the five page flags, one overlay stack owns the Esc key in the
//! main window, and the carry-over fixes from the P9 branch (undo toast never dropped, real
//! errors as error toasts, pending settings flushed on exit and account switch).

use zalo_rust::chat::{cloud_thread_position, Thread};
use zalo_rust::ui_core::overlay::{Overlay, OverlayStack};
use zalo_rust::ui_core::toast::{ToastKind, ToastQueue};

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

// ---------- Page value ----------

#[test]
fn cloud_is_found_by_send2me_id_only() {
    let fake = Thread { id: "111".into(), name: "Cloud của tôi".into(), ..Thread::default() };
    let real = Thread { id: "999".into(), name: "My Documents".into(), ..Thread::default() };
    let group = Thread { id: "999".into(), name: "x".into(), is_group: true, ..Thread::default() };
    let threads = vec![group, fake, real];
    assert_eq!(cloud_thread_position(&threads, "999"), Some(2));
    assert_eq!(cloud_thread_position(&threads, ""), None);
    assert_eq!(cloud_thread_position(&threads, "404"), None);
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
fn small_windows_beside_the_page_leave_its_keys_alone() {
    let mut stack = OverlayStack::default();
    assert!(stack.allow_pages());
    stack.open(Overlay::Reactions);
    stack.open(Overlay::EditHistory);
    assert!(stack.allow_pages());
    stack.open(Overlay::Forward);
    assert!(!stack.allow_pages());
}
