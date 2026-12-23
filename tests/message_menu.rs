//! Message context menu: group order, dividers, labels and height estimate.

use zalo_rust::message_menu::{MenuGroup, MenuRows};

const GROUPS: [MenuGroup; 5] = [
    MenuGroup::Quick,
    MenuGroup::Content,
    MenuGroup::Keep,
    MenuGroup::Create,
    MenuGroup::Manage,
];

fn menu_source() -> String {
    let source = include_str!("../src/gui/messages.rs").replace("\r\n", "\n");
    source
        .split("pub(super) fn bubble_context_menu(")
        .nth(1)
        .and_then(|rest| rest.split("let outer_menu_rect = area_resp.inner;").next())
        .unwrap_or_default()
        .to_string()
}

#[test]
fn empty_groups_draw_no_divider() {
    let text = MenuRows { quick: 4, content: 0, keep: 3, create: 4, manage: 2 };
    let shown = GROUPS.map(|group| text.divider_before(group));
    assert_eq!(shown, [true, false, true, true, true]);
    assert_eq!(text.dividers(), 4);
    assert_eq!(text.total(), 13);

    let expired = MenuRows { keep: 2, manage: 2, ..MenuRows::default() };
    assert_eq!(GROUPS.map(|group| expired.divider_before(group)), [false, false, true, false, true]);
}

#[test]
fn height_grows_with_rows_and_dividers() {
    let text = MenuRows { quick: 4, content: 0, keep: 3, create: 4, manage: 2 };
    let photo = MenuRows { content: 3, ..text };
    // Heights measured on the rendered menu.
    assert!((text.outer_height() - 474.0).abs() < 0.01);
    assert!((photo.outer_height() - text.outer_height() - 100.0).abs() < 0.01);
}

#[test]
fn menu_rows_keep_the_agreed_order() {
    let menu = menu_source();
    let order = [
        "MenuGroup::Quick",
        "\"Trả lời\"",
        "\"Chia sẻ\"",
        "\"Sao chép tin nhắn\"",
        "\"Sửa\"",
        "\"Dịch tin nhắn\"",
        "MenuGroup::Content",
        "\"Xem ảnh phóng to\"",
        "\"Tải ảnh về máy\"",
        "\"In ảnh…\"",
        "MenuGroup::Keep",
        "\"Ghim tin nhắn\"",
        "\"Lưu tin nhắn\"",
        "\"Nhắc tôi về tin này\"",
        "MenuGroup::Create",
        "\"Thêm vào ghi chú\"",
        "\"Tạo công việc\"",
        "\"Tạo lịch hẹn\"",
        "\"Hẹn giờ gửi tin nhắc…\"",
        "MenuGroup::Manage",
        "\"Chọn nhiều tin nhắn\"",
        "\"Xem lịch sử sửa\"",
        "\"Thu hồi\"",
        "\"Xóa chỉ ở phía tôi\"",
    ];
    let found: Vec<Option<usize>> = order.iter().map(|label| menu.find(label)).collect();
    for (label, at) in order.iter().zip(&found) {
        assert!(at.is_some(), "missing {label}");
    }
    assert!(found.windows(2).all(|pair| pair[0] < pair[1]), "order changed: {found:?}");
    assert!(!menu.contains("Hẹn giờ / Nhắc hẹn"));
    assert_eq!(menu.matches("\"Sao chép ảnh\"").count(), 1);
}
