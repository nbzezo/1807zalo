//! Rules of the shared controls that both frontends draw from: avatars, chat bubbles, toasts,
//! poll cards and the title bar.

use zalo_rust::poll::PollDetail;
use zalo_rust::ui_core::poll_card::{flags_line, summary, PollCardState};
use zalo_rust::ui_core::toast::{ToastKind, ToastLook, ToastTone};
use zalo_rust::ui_core::{avatar, bubble, title_bar};

#[test]
fn avatar_initials_use_the_first_and_last_word() {
    assert_eq!(avatar::initials("Nguyễn Văn Ánh"), "NÁ");
    assert_eq!(avatar::initials("hoàng"), "H");
    assert_eq!(avatar::initials("  (Nhóm)  gia đình! "), "NĐ");
    assert_eq!(avatar::initials("!!!"), "Z");
    assert_eq!(avatar::label("Nguyễn Văn Ánh", 20.0), "NÁ");
    assert_eq!(avatar::label("Nguyễn Văn Ánh", 12.0), "N");
}

#[test]
fn avatar_color_is_stable_and_differs_for_groups() {
    assert_eq!(avatar::color("An", false), avatar::color("An", false));
    assert_ne!(avatar::color("", false), avatar::color("", true));
    assert_eq!(avatar::color("", false), [64, 120, 192]);
    assert_eq!(avatar::color("A", false), [56, 148, 160]);
}

#[test]
fn a_bubble_of_one_line_is_a_pill() {
    use zalo_rust::ui_core::appearance::ConversationDensity;
    use zalo_rust::ui_core::type_scale::{line_height, TextRole};
    for density in ConversationDensity::ALL {
        let height = line_height(TextRole::Body) + 2.0 * density.bubble_padding().1;
        assert!(height <= 2.0 * bubble::RADIUS, "{density:?}: {height}");
    }
}

#[test]
fn toast_look_drops_the_status_emoji_and_splits_long_text() {
    let short = ToastLook::of("✅ Đã lưu ảnh. Xong", ToastKind::Info);
    assert_eq!((short.tone, short.headline, short.detail), (ToastTone::Good, "Đã lưu ảnh. Xong", None));
    let long = "Gửi tin nhắn thất bại. Kiểm tra kết nối mạng rồi gửi lại tin này nhé.";
    let look = ToastLook::of(long, ToastKind::Info);
    assert_eq!(look.tone, ToastTone::Failed);
    assert_eq!(look.headline, "Gửi tin nhắn thất bại");
    assert_eq!(look.detail, Some("Kiểm tra kết nối mạng rồi gửi lại tin này nhé."));
    assert_eq!(ToastLook::of("⚠️", ToastKind::Info).headline, "⚠️");
}

#[test]
fn toast_kind_wins_over_its_wording() {
    let tone = |text, kind| ToastLook::of(text, kind).tone;
    assert_eq!(tone("Lỗi", ToastKind::Success), ToastTone::Good);
    assert_eq!(tone("Đã xong", ToastKind::Error), ToastTone::Failed);
    assert_eq!(tone("Đã xong", ToastKind::Warning), ToastTone::Caution);
    assert_eq!(tone("Đang tải…", ToastKind::Info), ToastTone::Working);
    assert_eq!(tone("Dữ liệu chưa đầy đủ", ToastKind::Info), ToastTone::Caution);
}

#[test]
fn poll_wording_follows_the_rules_and_votes() {
    let plain = PollDetail::default();
    assert_eq!(flags_line(&plain), None);
    assert_eq!(summary(&plain, false), "Chưa có ai bình chọn");
    assert_eq!(summary(&plain, true), "Bình chọn để xem kết quả");
    let several = PollDetail { allow_multi_choices: true, is_anonymous: true, ..PollDetail::default() };
    assert_eq!(flags_line(&several).as_deref(), Some("Chọn nhiều phương án · Bình chọn ẩn danh"));
}

#[test]
fn a_poll_card_shows_the_draft_over_the_saved_votes() {
    let state = PollCardState { detail: Some(PollDetail::default()), draft: Some(vec![2]), ..PollCardState::default() };
    assert_eq!(state.shown_selection("1"), [2]);
    assert!(PollCardState::default().needs_fetch(0));
    assert!(!state.needs_fetch(0));
}

#[test]
fn title_bar_hints_say_what_the_buttons_will_do() {
    assert!(title_bar::close_hint(true).starts_with("Ẩn xuống khay hệ thống"));
    assert!(title_bar::close_hint(false).starts_with("Đóng ứng dụng"));
    assert_ne!(title_bar::maximize_hint(true), title_bar::maximize_hint(false));
}

#[cfg(target_os = "linux")]
#[test]
fn a_window_hides_only_while_a_tray_shows_the_icon() {
    assert!(!zalo_rust::app_core::tray::can_hide_window(), "no tray was started");
}

#[test]
fn a_group_picture_counts_the_members_it_leaves_out() {
    use zalo_rust::ui_core::avatar::{photo_url, GroupPicture};

    assert!(GroupPicture::parse(Some("https://example.invalid/a.jpg")).is_none(), "a photo of its own");
    assert!(GroupPicture::parse(Some("multi:3;An|;Bình|")).is_none(), "nobody has a photo");
    let places = |raw: &str| {
        let layout = GroupPicture::parse(Some(raw)).unwrap().layout(20.0);
        let mut shown: Vec<_> = layout.members.iter().map(|(index, _)| *index).collect();
        shown.sort_unstable();
        (shown, layout.more.map(|(text, _)| text))
    };
    assert_eq!(places("multi:2;An|u1;Bình|u2"), (vec![0, 1], None));
    assert_eq!(places("multi:3;An|u1;Bình|u2;Chi|u3"), (vec![0, 1, 2], None));
    assert_eq!(places("multi:4;An|u1;Bình|;Chi|u3;Dung|u4"), (vec![0, 1, 2, 3], None));
    assert_eq!(places("multi:12;An|u1;Bình|u2;Chi|u3;Dung|u4"), (vec![0, 1, 2], Some("+9".to_owned())));
    assert_eq!(places("multi:200;An|u1;Bình|u2;Chi|u3;Dung|u4").1.as_deref(), Some("99+"));
    assert_eq!(photo_url(Some("multi:2;An|u1;Bình|u2")), None);
}
