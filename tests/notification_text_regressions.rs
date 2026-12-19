//! Regression tests for T5 (A9, small part): notification text is passed to the
//! OS banner as data, and the updater no longer builds its own PowerShell command.

use zalo_rust::os_notify::sanitize_notification_text;

#[test]
fn strips_control_characters() {
    let raw = "dòng 1\ndòng 2\r\nnull\0byte esc\u{1b}[31mred\u{7f}tab\tend";
    let out = sanitize_notification_text(raw, 256);
    for bad in ['\n', '\r', '\0', '\u{1b}', '\u{7f}', '\t'] {
        assert!(!out.contains(bad), "control char {bad:?} survived in {out:?}");
    }
    assert!(out.contains("dòng 1"));
    assert!(out.contains("dòng 2"));
    assert!(out.contains("[31mred"));
    assert!(out.ends_with("end"));
}

#[test]
fn line_breaks_become_word_separators() {
    // Words on separate lines must not be glued together.
    assert_eq!(sanitize_notification_text("Sửa lỗi\nThêm tính năng", 256), "Sửa lỗi Thêm tính năng");
    assert_eq!(sanitize_notification_text("  a \r\n\r\n  b  ", 256), "a b");
}

#[test]
fn keeps_quotes_and_shell_metacharacters_verbatim() {
    // These are harmless once the text travels through environment variables.
    let raw = "it's ‘smart’ $(Start-Process calc) `whoami` ; & |";
    assert_eq!(sanitize_notification_text(raw, 256), raw);
}

#[test]
fn truncates_by_characters_with_vietnamese_diacritics() {
    let raw = "Đã có phiên bản mới với nhiều cải tiến đáng kể";
    let out = sanitize_notification_text(raw, 10);
    assert_eq!(out.chars().count(), 10);
    assert!(out.ends_with('…'));
    assert!(raw.starts_with(out.trim_end_matches('…')));
}

#[test]
fn truncates_by_characters_with_emoji() {
    let raw = "🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉";
    let out = sanitize_notification_text(raw, 5);
    assert_eq!(out.chars().count(), 5);
    assert_eq!(out, "🎉🎉🎉🎉…");
}

#[test]
fn short_text_is_unchanged_and_limits_are_inclusive() {
    assert_eq!(sanitize_notification_text("Xin chào", 8), "Xin chào");
    assert_eq!(sanitize_notification_text("", 8), "");
    assert_eq!(sanitize_notification_text("abc", 0), "");
    assert_eq!(sanitize_notification_text("abcdef", 1), "…");
}

#[test]
fn updater_no_longer_interpolates_powershell() {
    let src = include_str!("../src/updater.rs");
    assert!(!src.contains("BalloonTipText = '"), "updater.rs still builds a PowerShell balloon by interpolation");
    assert!(!src.contains("Command::new(\"powershell\")"), "updater.rs still spawns PowerShell itself");
    assert!(src.contains("os_notify::notify_update("), "updater.rs must delegate to os_notify");
}

#[test]
fn os_notify_windows_script_reads_text_from_environment() {
    let src = include_str!("../src/os_notify.rs");
    assert!(src.contains("$n.BalloonTipTitle = $env:CTDOZLITE_NOTIFY_TITLE;"));
    assert!(src.contains("$n.BalloonTipText = $env:CTDOZLITE_NOTIFY_BODY;"));
    assert!(!src.contains("BalloonTipText = '"));
}
