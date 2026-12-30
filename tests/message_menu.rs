//! What can be done with a message: the rows of its menu, the bar beside it and its translation.

use zalo_rust::app_core::model::translations::Translations;
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::{ChatMessage, Thread, VANISH_EXPIRED_TEXT};
use zalo_rust::ui_core::hover_bar::{hover_bar_place, Area, Bubble, HoverBar, PickerPlace, HOVER_BAR};
use zalo_rust::ui_core::message_menu::{
    answers_double_click, copied_image, menu_entries, MenuChoice, MenuFacts, MenuRows, MORE_REACTIONS,
};

fn text(text: &str) -> ChatMessage {
    ChatMessage { id: "1".into(), text: text.into(), ts: 1_700_000_000_000, ..ChatMessage::default() }
}

fn photo() -> ChatMessage {
    let url = "https://photo-stal-1.zdn.vn/a.jpg";
    let (link_url, link_thumb) = (Some(url.into()), Some(url.into()));
    ChatMessage { link_url, link_thumb, link_title: Some("Hình ảnh".into()), ..text("[Hình ảnh]") }
}

fn labels(msg: &ChatMessage, facts: MenuFacts) -> Vec<String> {
    menu_entries(msg, facts).into_iter().map(|entry| entry.label.into_owned()).collect()
}

const CREATE: [&str; 4] = ["Thêm vào ghi chú", "Tạo công việc", "Tạo lịch hẹn", "Hẹn giờ gửi tin nhắc…"];

#[test]
fn a_text_offers_the_agreed_rows_in_order() {
    let mut expected = vec!["Trả lời", "Chia sẻ", "Sao chép tin nhắn", "Dịch tin nhắn"];
    expected.extend(["Ghim tin nhắn", "Lưu tin nhắn", "Nhắc tôi về tin này"]);
    expected.extend(CREATE);
    expected.extend(["Chọn nhiều tin nhắn", "Xóa chỉ ở phía tôi"]);
    assert_eq!(labels(&text("Hello"), MenuFacts::default()), expected);

    let rows = MenuRows::count(&menu_entries(&text("Hello"), MenuFacts::default()));
    assert_eq!(rows, MenuRows { quick: 4, content: 0, keep: 3, create: 4, manage: 2 });
    assert_eq!(rows.dividers(), 4, "an empty group has no divider");
    // Heights measured on the rendered menu.
    assert!((rows.outer_height() - 474.0).abs() < 0.01);
    let more = MenuRows { content: 3, ..rows };
    assert!((more.outer_height() - rows.outer_height() - 100.0).abs() < 0.01);
}

#[test]
fn a_photo_is_copied_as_a_picture() {
    let all = labels(&photo(), MenuFacts::default());
    assert!(copied_image(&photo()).is_some());
    assert!(all.contains(&"Sao chép ảnh".to_owned()) && !all.contains(&"Sao chép tin nhắn".to_owned()), "{all:?}");
    let place = all.iter().position(|label| label == "Xem ảnh phóng to").expect("photo rows");
    assert_eq!(all[place + 1..place + 4], ["Tải ảnh về máy", "In ảnh…", "Ghim tin nhắn"]);
}

#[test]
fn a_message_that_disappeared_can_only_be_put_in_order() {
    let gone = ChatMessage { reactions: vec!["❤️".into()], ..text(VANISH_EXPIRED_TEXT) };
    let facts = MenuFacts { note_open: true, uploadable: true, ..MenuFacts::default() };
    assert_eq!(labels(&gone, facts), ["Ghim tin nhắn", "Lưu tin nhắn", "Chọn nhiều tin nhắn", "Xóa chỉ ở phía tôi"]);
    assert!(!answers_double_click(&gone, false));
    assert!(answers_double_click(&text("Chào"), false) && !answers_double_click(&text("Chào"), true));
}

#[test]
fn own_and_changed_messages_offer_their_rows() {
    let own = ChatMessage { is_outgoing: true, edited: true, is_pinned: true, is_starred: true, ..text("Chào") };
    let all = labels(&own, MenuFacts { note_open: true, ..MenuFacts::default() });
    for label in ["Bỏ ghim tin nhắn", "Bỏ lưu tin nhắn", "Xem lịch sử sửa", "Thu hồi", "Trích vào ghi chú đang mở"]
    {
        assert!(all.contains(&label.to_owned()), "{label} is missing in {all:?}");
    }
    let taken_back = ChatMessage { is_outgoing: true, ..text("[Tin nhắn đã thu hồi]") };
    let all = labels(&taken_back, MenuFacts::default());
    assert!(!all.contains(&"Thu hồi".to_owned()) && !all.contains(&"Tạo công việc".to_owned()));
}

#[test]
fn stored_files_offer_what_can_change_about_them() {
    let kept = |facts| labels(&text("Chào"), facts).into_iter().find(|label| label.contains("giữ"));
    let facts = MenuFacts { on_drive: true, ..MenuFacts::default() };
    assert_eq!(kept(facts).as_deref(), Some("Tải về và luôn giữ trên máy"));
    assert_eq!(kept(MenuFacts { kept: Some(true), ..facts }).as_deref(), Some("Bỏ luôn giữ trên máy"));
    assert_eq!(kept(MenuFacts { kept: Some(false), ..facts }).as_deref(), Some("Luôn giữ trên máy"));
    assert_eq!(kept(MenuFacts::default()), None);
}

fn waits(translations: &Translations, msg: &ChatMessage) -> bool {
    let facts = MenuFacts { translating: translations.is_waiting("t", &msg.id), ..MenuFacts::default() };
    menu_entries(msg, facts).iter().any(|entry| entry.choice == MenuChoice::Translating)
}

#[test]
fn a_failed_translation_can_be_asked_for_again() {
    let mut translations = Translations::default();
    let mut threads = [Thread { id: "t".into(), messages: vec![text("Hello")], ..Thread::default() }];
    let msg = text("Hello");
    let Some(WorkerCmd::TranslateMessage { generation: first, .. }) = translations.ask("t", &msg, "auto", "vi") else {
        panic!("the first request is sent");
    };
    assert!(waits(&translations, &msg));
    assert!(translations.ask("t", &msg, "en", "vi").is_none(), "one at a time");
    assert!(translations.answered(&mut threads, ("t", "1"), first, None));
    assert!(!waits(&translations, &msg), "the menu offers to translate again");

    let Some(WorkerCmd::TranslateMessage { generation, .. }) = translations.ask("t", &msg, "en", "vi") else {
        panic!("the second request is sent");
    };
    assert!(!translations.answered(&mut threads, ("t", "1"), first, Some("cũ".into())), "an old answer");
    assert!(translations.answered(&mut threads, ("t", "1"), generation, Some("Xin chào".into())));
    assert_eq!(threads[0].messages[0].translation.as_deref(), Some("Xin chào"));
    assert!(labels(&threads[0].messages[0], MenuFacts::default()).contains(&"Ẩn bản dịch".to_owned()));
}

#[test]
fn a_message_that_disappears_meanwhile_gets_no_translation() {
    let mut translations = Translations::default();
    let mut threads = [Thread { id: "t".into(), messages: vec![text(VANISH_EXPIRED_TEXT)], ..Thread::default() }];
    assert!(translations.ask("t", &text("Hello"), "auto", "vi").is_some());
    assert!(translations.answered(&mut threads, ("t", "1"), 1, Some("Xin chào".into())));
    assert_eq!(threads[0].messages[0].translation, None);
}

const VIEW: Area = Area { left: 400.0, top: 60.0, right: 1000.0, bottom: 600.0 };

fn bubble(key: u8, left: f32, top: f32, right: f32, bottom: f32) -> Bubble<u8> {
    Bubble { key, area: Area { left, top, right, bottom }, outgoing: false }
}

#[test]
fn the_bar_stands_beside_the_message_or_above_it() {
    let small = Area { left: 440.0, top: 200.0, right: 600.0, bottom: 240.0 };
    assert_eq!(hover_bar_place(small, VIEW, false), Area::sized(606.0, 206.0, HOVER_BAR.0, HOVER_BAR.1));
    let own = Area { left: 800.0, right: 980.0, ..small };
    assert_eq!(hover_bar_place(own, VIEW, true).right, 794.0);
    let wide = Area { right: 950.0, ..small };
    assert_eq!(hover_bar_place(wide, VIEW, false), Area::sized(831.0, 168.0, HOVER_BAR.0, HOVER_BAR.1));
    let tall = Area { top: -500.0, bottom: 1500.0, ..small };
    let bar = hover_bar_place(tall, VIEW, false);
    assert!(bar.top >= VIEW.top && bar.bottom <= VIEW.bottom);
}

#[test]
fn the_bar_follows_the_pointer_and_opens_the_reactions() {
    let bubbles = [bubble(1, 440.0, 200.0, 600.0, 240.0), bubble(2, 440.0, 244.0, 600.0, 284.0)];
    let follow = |now: Option<&HoverBar<u8>>, pointer| HoverBar::follow(now, pointer, VIEW, &bubbles);
    assert_eq!(follow(None, (700.0, 220.0)), None);
    let bar = follow(None, (500.0, 220.0)).expect("over the first message");
    assert_eq!((bar.bubble.key, bar.picker), (1, None));
    assert_eq!(follow(Some(&bar), (500.0, 270.0)).map(|bar| bar.bubble.key), Some(2));

    let place = bar.place(VIEW);
    let heart = (place.left + 15.0, place.top + 14.0);
    let open = follow(Some(&bar), heart).expect("on the heart");
    assert_eq!((open.bubble.key, open.picker), (1, Some(false)));
    let picker = open.picker_place(VIEW).expect("open").area;
    let more = HoverBar { picker: Some(true), ..open.clone() };
    let inside = (picker.left + 20.0, picker.top + 20.0);
    assert_eq!(follow(Some(&more), inside).map(|bar| bar.picker), Some(Some(true)), "all of them stay");
    let away = follow(Some(&open), (500.0, 220.0)).expect("back on the message");
    assert_eq!(away.picker, None, "the reactions close");
    assert_eq!(follow(Some(&bar), (900.0, 500.0)), None);
    assert_eq!(HoverBar::follow(Some(&bar), (500.0, 220.0), VIEW, &bubbles[1..]), None, "its message went away");
}

/// The pointer goes from the heart to each reaction in a straight line, or a little past it.
#[test]
fn the_reactions_stay_open_on_the_way_to_them() {
    for (top, right) in [(300.0, 600.0), (300.0, 950.0), (70.0, 600.0)] {
        let bubbles = [bubble(1, 440.0, top, right, top + 40.0), bubble(2, 440.0, top - 44.0, 960.0, top - 4.0)];
        let mut bar = HoverBar { bubble: bubbles[0].clone(), picker: None };
        let place = bar.place(VIEW);
        let heart = (place.left + 15.0, place.top + 14.0);
        bar = HoverBar::follow(Some(&bar), heart, VIEW, &bubbles).expect("on the heart");
        let picker = bar.picker_place(VIEW).expect("open");
        let beyond = if picker.area.top < place.top { picker.area.top - 12.0 } else { picker.area.bottom + 12.0 };
        for column in 0..7 {
            let cell = picker.quick_cell(column);
            let x = (cell.left + cell.right) * 0.5;
            for goal in [(x, (cell.top + cell.bottom) * 0.5), (x, beyond)] {
                let mut now = bar.clone();
                for step in 0..=20 {
                    let part = step as f32 / 20.0;
                    let at = (heart.0 + (goal.0 - heart.0) * part, heart.1 + (goal.1 - heart.1) * part);
                    now = HoverBar::follow(Some(&now), at, VIEW, &bubbles).expect("the bar stays");
                    assert_eq!((now.bubble.key, now.picker), (1, Some(false)), "{column}: {at:?} of {picker:?}");
                }
            }
        }
    }
}

#[test]
fn the_reactions_stay_on_screen_with_the_plus_in_place() {
    let view = Area::sized(0.0, 0.0, 420.0, 400.0);
    let within = |inner: Area, outer: Area| {
        inner.left >= outer.left && inner.right <= outer.right && inner.top >= outer.top && inner.bottom <= outer.bottom
    };
    for top in [10.0, 100.0, 190.0, 300.0, 360.0] {
        for left in [8.0, 150.0, 290.0] {
            let bar = Area::sized(left, top, HOVER_BAR.0, HOVER_BAR.1);
            let [few, all] = [false, true].map(|expanded| PickerPlace::new(bar, view, expanded));
            assert!(within(all.area, view), "{bar:?} {all:?}");
            assert!(all.area.bottom <= bar.top || all.area.top >= bar.bottom, "it covers the bar: {all:?}");
            assert_eq!(few.quick_cell(6), all.quick_cell(6));
            assert!(within(all.more_cell(MORE_REACTIONS.len() - 1), all.area));
            assert!(all.divider() > all.area.top && all.divider() < all.area.bottom);
        }
    }
}
