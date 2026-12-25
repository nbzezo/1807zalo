//! Toast queue: at most three toasts, errors pinned, severity instead of emoji (P9b, U3).

use zalo_rust::ui_core::toast::{toast_lifetime_ms, ToastKind, ToastQueue, TOAST_MAX_VISIBLE};

fn texts(q: &ToastQueue<&'static str>) -> Vec<String> {
    q.entries().iter().map(|e| e.text.clone()).collect()
}

#[test]
fn warning_lasts_eight_seconds_and_old_timings_hold() {
    assert_eq!(toast_lifetime_ms(ToastKind::Warning, 10, false), Some(8000));
    assert_eq!(toast_lifetime_ms(ToastKind::Warning, 200, true), Some(8000));
    assert_eq!(toast_lifetime_ms(ToastKind::Error, 10, false), None);
    assert_eq!(toast_lifetime_ms(ToastKind::Info, 10, false), Some(4000));
}

#[test]
fn at_most_three_toasts_newest_last() {
    assert_eq!(TOAST_MAX_VISIBLE, 3);
    let mut q = ToastQueue::default();
    for (i, t) in ["a", "b", "c", "d"].into_iter().enumerate() {
        q.push(t, ToastKind::Info, None, i as f64);
    }
    assert_eq!(texts(&q), ["b", "c", "d"]);
}

#[test]
fn a_new_toast_never_pushes_out_a_pinned_error() {
    let mut q = ToastQueue::default();
    q.push("lỗi", ToastKind::Error, Some("retry"), 0.0);
    q.push("x", ToastKind::Info, None, 1.0);
    q.push("y", ToastKind::Success, None, 2.0);
    q.push("z", ToastKind::Warning, None, 3.0);
    assert_eq!(texts(&q), ["lỗi", "y", "z"]);
    assert_eq!(q.entries()[0].action, Some("retry"));
}

#[test]
fn when_all_are_errors_the_oldest_error_goes() {
    let mut q = ToastQueue::<&str>::default();
    for (i, t) in ["e1", "e2", "e3", "e4"].into_iter().enumerate() {
        q.push(t, ToastKind::Error, None, i as f64);
    }
    assert_eq!(texts(&q), ["e2", "e3", "e4"]);
}

#[test]
fn errors_never_expire_and_others_do() {
    let mut q = ToastQueue::<&str>::default();
    q.push("e", ToastKind::Error, None, 0.0);
    q.push("i", ToastKind::Info, None, 0.0);
    q.push("w", ToastKind::Warning, None, 0.0);
    q.expire(3.9, |_| false);
    assert_eq!(texts(&q), ["e", "i", "w"]);
    q.expire(4.1, |_| false);
    assert_eq!(texts(&q), ["e", "w"]);
    q.expire(8.1, |_| false);
    assert_eq!(texts(&q), ["e"]);
    q.expire(1.0e6, |_| false);
    assert_eq!(texts(&q), ["e"]);
}

#[test]
fn toasts_with_an_action_live_six_seconds() {
    let mut q = ToastQueue::default();
    q.push("đã lưu", ToastKind::Info, Some("reveal"), 0.0);
    q.expire(5.0, |_| true);
    assert_eq!(q.entries().len(), 1);
    q.expire(6.1, |_| true);
    assert!(q.entries().is_empty());
}

#[test]
fn same_text_and_kind_refreshes_instead_of_stacking() {
    let mut q = ToastQueue::default();
    let a = q.push("Đã sao chép", ToastKind::Info, None, 0.0);
    assert!(a.is_some());
    q.push("khác", ToastKind::Info, None, 1.0);
    let b = q.push("Đã sao chép", ToastKind::Info, Some("undo"), 3.5);
    assert_eq!(a, b);
    assert_eq!(q.entries().len(), 2);
    q.expire(5.2, |_| false);
    assert_eq!(texts(&q), ["Đã sao chép"]);
    assert_eq!(q.entries()[0].action, Some("undo"));
    let c = q.push("Đã sao chép", ToastKind::Error, None, 6.0);
    assert_ne!(a, c);
    assert_eq!(q.entries().len(), 2);
}

#[test]
fn dismiss_removes_only_that_toast() {
    let mut q = ToastQueue::<&str>::default();
    let a = q.push("a", ToastKind::Error, None, 0.0).expect("room");
    let b = q.push("b", ToastKind::Error, None, 0.0).expect("room");
    let gone = q.dismiss(a);
    assert_eq!(gone.map(|e| e.text), Some("a".to_string()));
    assert_eq!(texts(&q), ["b"]);
    assert!(q.dismiss(a).is_none());
    assert_eq!(q.entries()[0].id, b);
}

#[test]
fn hold_pauses_one_toast_only() {
    let mut q = ToastQueue::<&str>::default();
    let a = q.push("a", ToastKind::Info, None, 0.0).expect("room");
    q.push("b", ToastKind::Info, None, 0.0);
    q.hold(a, 3.9);
    q.expire(4.5, |_| false);
    assert_eq!(texts(&q), ["a"]);
    q.expire(7.8, |_| false);
    assert!(q.entries().is_empty());
}

#[test]
fn ids_are_unique_and_clear_empties_the_queue() {
    let mut q = ToastQueue::<&str>::default();
    let a = q.push("a", ToastKind::Info, None, 0.0);
    let b = q.push("b", ToastKind::Info, None, 0.0);
    assert_ne!(a, b);
    q.clear();
    assert!(q.is_empty());
    let c = q.push("c", ToastKind::Info, None, 0.0);
    assert_ne!(c, a);
    assert_ne!(c, b);
}

#[test]
fn elapsed_fraction_tracks_lifetime() {
    let mut q = ToastQueue::<&str>::default();
    q.push("a", ToastKind::Info, None, 10.0);
    let e = &q.entries()[0];
    assert!((e.elapsed_ms(12.0) as i64 - 2000).abs() <= 1);
    assert_eq!(e.elapsed_ms(9.0), 0);
}

/// Source pin: the GUI keeps a queue, not one overwritable slot.
#[test]
fn gui_uses_the_queue() {
    let gui = std::fs::read_to_string("src/gui.rs")
        .expect("read src/gui.rs")
        .replace("\r\n", "\n");
    assert!(gui.contains("toasts: toast::ToastQueue<ToastAction>"));
    assert!(!gui.contains("toast_notice:"));
}

#[test]
fn a_queue_full_of_errors_keeps_them_and_skips_an_ordinary_toast() {
    let mut q = ToastQueue::default();
    q.push("e1", ToastKind::Error, Some("retry"), 0.0);
    q.push("e2", ToastKind::Error, None, 1.0);
    q.push("e3", ToastKind::Error, None, 2.0);
    assert_eq!(q.push("Đã sao chép", ToastKind::Info, None, 3.0), None);
    assert_eq!(q.push("chú ý", ToastKind::Warning, None, 3.0), None);
    assert_eq!(texts(&q), ["e1", "e2", "e3"]);
    assert_eq!(q.entries()[0].action, Some("retry"));
}

#[test]
fn a_refreshed_toast_becomes_the_newest_and_is_not_evicted_first() {
    let mut q = ToastQueue::<&str>::default();
    q.push("đang chạy", ToastKind::Warning, None, 0.0);
    q.push("b", ToastKind::Info, None, 1.0);
    q.push("đang chạy", ToastKind::Warning, None, 2.0);
    assert_eq!(texts(&q), ["b", "đang chạy"]);
    q.push("c", ToastKind::Info, None, 3.0);
    q.push("d", ToastKind::Info, None, 4.0);
    assert_eq!(texts(&q), ["đang chạy", "c", "d"]);
}

#[test]
fn dismissing_a_later_toast_keeps_the_earlier_ones() {
    let mut q = ToastQueue::<&str>::default();
    q.push("a", ToastKind::Error, None, 0.0);
    let b = q.push("b", ToastKind::Error, None, 0.0).expect("room");
    q.push("c", ToastKind::Info, None, 0.0);
    assert_eq!(q.dismiss(b).map(|e| e.text), Some("b".to_string()));
    assert_eq!(texts(&q), ["a", "c"]);
}
