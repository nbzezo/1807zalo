//! Screen-reader label builders (UI/UX plan, wave 4, PR-11). Pure functions only.

use zalo_rust::ui_core::a11y::{
    accessible_bubble_label, accessible_row_label, new_message_announcement, MASKED_ANNOUNCEMENT,
};

#[test]
fn group_row_reads_name_unread_time_and_preview() {
    assert_eq!(
        accessible_row_label("Dự án Hạ Long", true, 2, false, "14:15", "Phạm Quốc Việt: …"),
        "Nhóm Dự án Hạ Long, 2 tin chưa đọc, 14:15, Phạm Quốc Việt: …"
    );
}

#[test]
fn row_skips_empty_parts_and_never_doubles_the_group_prefix() {
    assert_eq!(accessible_row_label("Kế toán", true, 3, true, "", ""), "Nhóm Kế toán, 3 tin chưa đọc, có nhắc đến bạn");
    assert_eq!(accessible_row_label("Lan", false, 0, false, "", ""), "Lan");
    assert_eq!(accessible_row_label("Nhóm Kế toán", true, 0, false, "09:00", ""), "Nhóm Kế toán, 09:00");
    assert_eq!(accessible_row_label("  Minh  ", false, 5, false, " ", " Ok "), "Minh, 5 tin chưa đọc, Ok");
}

#[test]
fn bubble_reads_sender_time_text_and_status() {
    assert_eq!(
        accessible_bubble_label("Lan", true, "14:15", "Hẹn mai nhé", Some("Đã xem")),
        "Bạn, 14:15: Hẹn mai nhé, Đã xem"
    );
    assert_eq!(accessible_bubble_label("Lan", false, "14:16", "Ok", None), "Lan, 14:16: Ok");
    assert_eq!(accessible_bubble_label("Lan", false, "", "", Some(" ")), "Lan");
}

#[test]
fn announcements_respect_notification_masking() {
    assert_eq!(new_message_announcement("Lan", "Chào", true), MASKED_ANNOUNCEMENT);
    assert_eq!(new_message_announcement("Lan", "Chào", false), "Tin nhắn mới từ Lan: Chào");
    assert_eq!(new_message_announcement("Lan", "  ", false), "Tin nhắn mới từ Lan");
}
