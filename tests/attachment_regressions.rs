//! Attachment file names and extensions.

use zalo_rust::chat::{attachment_file_extension, resolve_attachment_file_name};

#[test]
fn resolve_attachment_file_name_strips_trailing_size_suffix() {
    assert_eq!(
        resolve_attachment_file_name(
            Some("Flight Booking CTA Preference Test Report.pdf (183.1 KB)"),
            "[Tập tin] Flight Booking CTA Preference Test Report.pdf",
            "https://cdn.example.com/renewMedia?foo=1",
        ),
        "Flight Booking CTA Preference Test Report.pdf"
    );
    assert_eq!(
        resolve_attachment_file_name(
            Some("4B-Trees2.ppt (1.4 MB)"),
            "[Tập tin] 4B-Trees2.ppt",
            "https://cdn.example.com/file.ppt",
        ),
        "4B-Trees2.ppt"
    );
    assert_eq!(
        resolve_attachment_file_name(
            None,
            "[Tập tin] tiny.txt (512 B)",
            "https://cdn.example.com/renewMedia",
        ),
        "tiny.txt"
    );
    assert_eq!(
        resolve_attachment_file_name(
            Some("archive.tar.gz (2.0 GB)"),
            "",
            "",
        ),
        "archive.tar.gz"
    );
}

#[test]
fn resolve_attachment_file_name_keeps_legitimate_parentheses() {
    assert_eq!(
        resolve_attachment_file_name(Some("report (final).pdf"), "", ""),
        "report (final).pdf"
    );
    assert_eq!(
        resolve_attachment_file_name(Some("photo (2).jpg"), "", ""),
        "photo (2).jpg"
    );
    assert_eq!(
        resolve_attachment_file_name(Some("report.pdf (copy)"), "", ""),
        "report.pdf (copy)"
    );
    assert_eq!(
        resolve_attachment_file_name(Some("Tin nhắn thoại (00:15)"), "", ""),
        "Tin nhắn thoại (00_15)"
    );
    assert_eq!(
        resolve_attachment_file_name(Some("Hình ảnh (1200×800 · 1.2 MB)"), "", ""),
        "Hình ảnh (1200×800 · 1.2 MB)"
    );
}

#[test]
fn attachment_file_extension_handles_size_suffix_and_edge_cases() {
    assert_eq!(
        attachment_file_extension("Flight Booking CTA Preference Test Report.pdf (183.1 KB)"),
        "pdf"
    );
    assert_eq!(attachment_file_extension("4B-Trees2.ppt (1.4 MB)"), "ppt");
    assert_eq!(attachment_file_extension("tiny.TXT (512 B)"), "txt");
    assert_eq!(attachment_file_extension("report (final).pdf"), "pdf");
    assert_eq!(attachment_file_extension("pdf"), "");
    assert_eq!(attachment_file_extension("README"), "");
    assert_eq!(attachment_file_extension(".gitignore"), "");
    assert_eq!(attachment_file_extension("file."), "");
}
