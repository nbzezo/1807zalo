//! Marker rewriting keeps the line layout of a message.

use zalo_rust::gui::test_api::sanitize_message_markers;

#[test]
fn keeps_line_breaks_and_blank_lines() {
    let pasted = "Dòng 1\nDòng 2\n\nĐoạn mới\r\n  thụt lề";
    assert_eq!(sanitize_message_markers(pasted), "Dòng 1\nDòng 2\n\nĐoạn mới\r\n  thụt lề");
}

#[test]
fn rewrites_markers_without_touching_separators() {
    let raw = "  [Hình ảnh]\nxem #ami_01ab nhé\n[^12^]\t[Tập tin]  ";
    assert_eq!(
        sanitize_message_markers(raw),
        "Hình ảnh\nxem Nhãn dán nhé\nNhãn dán\tTập tin"
    );
}
