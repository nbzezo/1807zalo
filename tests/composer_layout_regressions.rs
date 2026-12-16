//! Regressions for the narrow-window composer and chat header: the toolbar stays on one row
//! with a "…" menu, the composer is never pushed below the window, and the header title keeps
//! its room before the action buttons.

use zalo_rust::gui::responsive::{
    chat_stream_height, composer_reserved_height, composer_visible_lines, header_actions_fit,
    toolbar_layout, ComposerTool, HeaderAction, COMPOSER_TOOLS_DISPLAY_ORDER, HEADER_TITLE_MIN_W,
};

/// Width of the toolbar row for a chat column `chat_w` wide (frame padding 14 px per side).
fn toolbar_row_for_chat(chat_w: f32) -> f32 {
    chat_w - 28.0
}

#[test]
fn chat_268px_keeps_five_buttons_and_a_menu_with_hd_and_schedule() {
    let layout = toolbar_layout(toolbar_row_for_chat(268.0));
    assert_eq!(
        layout.visible,
        vec![
            ComposerTool::Sticker,
            ComposerTool::Image,
            ComposerTool::Attach,
            ComposerTool::Screenshot,
            ComposerTool::Voice,
        ]
    );
    assert_eq!(layout.overflowed, vec![ComposerTool::Hd, ComposerTool::Schedule]);
    assert!(layout.show_divider);
}

#[test]
fn chat_from_290px_shows_all_seven_buttons_without_a_menu() {
    for chat_w in [290.0_f32, 320.0, 440.0, 652.0, 1200.0] {
        let layout = toolbar_layout(toolbar_row_for_chat(chat_w));
        assert_eq!(layout.visible, COMPOSER_TOOLS_DISPLAY_ORDER.to_vec(), "chat {chat_w}");
        assert!(layout.overflowed.is_empty());
    }
}

#[test]
fn toolbar_always_fits_one_row_and_keeps_the_sticker_button() {
    for chat_w in [240.0_f32, 268.0, 290.0, 320.0, 440.0, 652.0] {
        let row_w = toolbar_row_for_chat(chat_w);
        let layout = toolbar_layout(row_w);
        assert!(layout.width() <= row_w, "chat {chat_w}: {} > {row_w}", layout.width());
        assert!(layout.visible.contains(&ComposerTool::Sticker));
        assert_eq!(layout.visible.len() + layout.overflowed.len(), 7);
        assert_eq!(layout.show_divider, {
            layout.visible.contains(&ComposerTool::Screenshot)
                && layout.visible.contains(&ComposerTool::Voice)
        });
    }
    let tiny = toolbar_layout(0.0);
    assert_eq!(tiny.visible, vec![ComposerTool::Sticker]);
    assert_eq!(toolbar_layout(f32::NAN).visible, vec![ComposerTool::Sticker]);
}

#[test]
fn hidden_buttons_keep_the_left_to_right_order() {
    let mut row = 0.0_f32;
    while row <= 300.0 {
        let layout = toolbar_layout(row);
        let order = |list: &[ComposerTool]| {
            list.iter()
                .map(|t| COMPOSER_TOOLS_DISPLAY_ORDER.iter().position(|d| d == t))
                .collect::<Vec<_>>()
        };
        let vis = order(&layout.visible);
        assert!(vis.windows(2).all(|w| w[0] < w[1]), "row {row}");
        let over = order(&layout.overflowed);
        assert!(over.windows(2).all(|w| w[0] < w[1]), "row {row}");
        row += 2.0;
    }
}

#[test]
fn composer_always_stays_inside_the_window() {
    let mut avail = 360.0_f32;
    while avail <= 1600.0 {
        let mut composer = 64.0_f32;
        while composer <= avail * 0.5 {
            let stream = chat_stream_height(avail, composer);
            assert!(stream + composer <= avail + 1e-3, "avail {avail}, composer {composer}");
            assert!(stream >= 48.0);
            composer += 7.0;
        }
        avail += 20.0;
    }
    assert_eq!(chat_stream_height(f32::NAN, 118.0), 64.0);
    assert_eq!(chat_stream_height(500.0, f32::NAN), 500.0);
}

#[test]
fn measured_composer_height_wins_over_the_estimate() {
    assert_eq!(composer_reserved_height(Some(162.0), 118.0), 162.0);
    assert_eq!(composer_reserved_height(None, 118.0), 118.0);
    assert_eq!(composer_reserved_height(Some(f32::NAN), 118.0), 118.0);
    assert_eq!(composer_reserved_height(Some(0.0), 118.0), 118.0);
}

#[test]
fn composer_lines_are_capped_at_five() {
    assert_eq!(composer_visible_lines(0), 1);
    assert_eq!(composer_visible_lines(1), 1);
    assert_eq!(composer_visible_lines(4), 4);
    assert_eq!(composer_visible_lines(40), 5);
}

fn header_actions(btn: f32, video_w: f32) -> Vec<(HeaderAction, f32)> {
    vec![
        (HeaderAction::Drawer, btn),
        (HeaderAction::Video, video_w),
        (HeaderAction::Audio, btn),
        (HeaderAction::Vanish, btn),
        (HeaderAction::Search, btn),
    ]
}

#[test]
fn header_title_keeps_140px_at_common_widths() {
    for avail in [300.0_f32, 440.0, 600.0] {
        let (btn, gap, extra) = if avail < 400.0 { (30.0, 2.0, 10.0) } else { (34.0, 4.0, 22.0) };
        let fit = header_actions_fit(avail, HEADER_TITLE_MIN_W, &header_actions(btn, btn), gap, extra, btn);
        assert!(avail - fit.actions_w >= HEADER_TITLE_MIN_W, "avail {avail}: title {}", avail - fit.actions_w);
        assert!(fit.visible.contains(&HeaderAction::Drawer));
        assert!(fit.visible.contains(&HeaderAction::Audio));
    }
}

#[test]
fn header_buttons_overflow_in_the_agreed_order() {
    let actions = header_actions(30.0, 30.0);
    let wide = header_actions_fit(600.0, 140.0, &actions, 2.0, 10.0, 30.0);
    assert!(wide.overflowed.is_empty());
    let mid = header_actions_fit(300.0, 140.0, &actions, 2.0, 10.0, 30.0);
    assert_eq!(mid.overflowed, vec![HeaderAction::Vanish, HeaderAction::Search]);
    let tight = header_actions_fit(150.0, 140.0, &actions, 2.0, 10.0, 30.0);
    assert_eq!(
        tight.overflowed,
        vec![HeaderAction::Video, HeaderAction::Vanish, HeaderAction::Search]
    );
    assert_eq!(tight.visible, vec![HeaderAction::Drawer, HeaderAction::Audio]);
}

#[test]
fn drawer_and_audio_buttons_never_overflow() {
    let actions = header_actions(34.0, 96.0);
    let mut avail = 0.0_f32;
    while avail <= 900.0 {
        let fit = header_actions_fit(avail, 140.0, &actions, 4.0, 22.0, 34.0);
        assert!(fit.visible.contains(&HeaderAction::Drawer), "avail {avail}");
        assert!(fit.visible.contains(&HeaderAction::Audio), "avail {avail}");
        assert!(!fit.overflowed.contains(&HeaderAction::Drawer));
        avail += 5.0;
    }
}

#[test]
fn short_titles_need_less_room() {
    let actions = header_actions(30.0, 30.0);
    let short = header_actions_fit(240.0, 60.0, &actions, 2.0, 10.0, 30.0);
    assert!(short.overflowed.is_empty());
}

#[test]
fn threads_without_calls_still_fit() {
    let actions = vec![
        (HeaderAction::Drawer, 30.0),
        (HeaderAction::Vanish, 30.0),
        (HeaderAction::Search, 30.0),
    ];
    let fit = header_actions_fit(230.0, 140.0, &actions, 2.0, 10.0, 30.0);
    assert!(230.0 - fit.actions_w >= 140.0);
    assert!(fit.visible.contains(&HeaderAction::Drawer));
}
