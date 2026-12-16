//! Regression: NFD (decomposed) Vietnamese text must render as composed NFC.

use std::borrow::Cow;

use zalo_rust::gui::sanitize_sidebar_preview_text;
use zalo_rust::text_norm::nfc;

#[test]
fn nfd_vietnamese_composes_to_nfc() {
    // "kiểm tra hướng" typed with combining marks (Unikey "Unicode tổ hợp").
    let nfd = "kie\u{0302}\u{0309}m tra hu\u{031B}o\u{031B}\u{0301}ng";
    assert_eq!(nfc(nfd), "kiểm tra hướng");
}

#[test]
fn already_nfc_text_is_borrowed() {
    let s = "vâng bên em đang kiểm tra hướng Viettel";
    assert!(matches!(nfc(s), Cow::Borrowed(_)));
    assert!(matches!(nfc("plain ascii"), Cow::Borrowed(_)));
    assert!(matches!(nfc(""), Cow::Borrowed(_)));
}

#[test]
fn emoji_and_mixed_text_survive() {
    assert_eq!(nfc("Đã gửi 👍 đi\u{0300}"), "Đã gửi 👍 đì");
}

#[test]
fn sidebar_preview_is_normalized() {
    let nfd = "hu\u{031B}o\u{031B}\u{0301}ng Viettel";
    assert_eq!(sanitize_sidebar_preview_text(nfd), "hướng Viettel");
}

#[test]
fn adopted_thread_name_is_composed() {
    let mut t = zalo_rust::chat::Thread {
        id: "123".into(),
        ..Default::default()
    };
    // "Nguyễn Hướng" in NFD.
    let nfd = "Nguye\u{0302}\u{0303}n Hu\u{031B}o\u{031B}\u{0301}ng".to_string();
    zalo_rust::chat::adopt_thread_name(&mut t, nfd, true);
    assert_eq!(t.name, "Nguyễn Hướng");
}
