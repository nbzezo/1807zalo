//! Regressions for the narrow-window composer and chat header: the toolbar stays on one row
//! with a "…" menu, the composer is never pushed below the window, and the header title keeps
//! its room before the action buttons.

use zalo_rust::gui::responsive::{chat_stream_height, composer_reserved_height, composer_visible_lines};
use zalo_rust::ui_core::chat_header::{header_actions_fit, header_title_fit, HeaderAction, HEADER_TITLE_MIN_W};
use zalo_rust::ui_core::composer_bar::{
    composer_bar_layout, toolbar_layout, ComposerTool, COMPOSER_SEND_ICON_W, COMPOSER_TOOLS_DISPLAY_ORDER,
    COMPOSER_TOOL_GAP,
};
use zalo_rust::ui_core::workspace_layout::{filter_tabs_fit, FILTER_TABS_MORE_W};

/// Width of the tool row for a chat column `chat_w` wide (14 px frame and 8 px box padding per side).
fn tool_row_for_chat(chat_w: f32) -> f32 {
    chat_w - 44.0
}

#[test]
fn tools_are_grouped_attach_then_express_then_schedule() {
    assert_eq!(
        COMPOSER_TOOLS_DISPLAY_ORDER,
        [
            ComposerTool::Image,
            ComposerTool::Attach,
            ComposerTool::Screenshot,
            ComposerTool::Sticker,
            ComposerTool::Voice,
            ComposerTool::Schedule,
        ]
    );
}

#[test]
fn chat_268px_keeps_four_tools_and_a_menu_with_screenshot_and_schedule() {
    let bar = composer_bar_layout(tool_row_for_chat(268.0), None);
    assert_eq!(
        bar.tools.visible,
        vec![ComposerTool::Image, ComposerTool::Attach, ComposerTool::Sticker, ComposerTool::Voice]
    );
    assert_eq!(bar.tools.overflowed, vec![ComposerTool::Screenshot, ComposerTool::Schedule]);
    assert!(bar.tools.show_divider);
}

#[test]
fn chat_from_290px_shows_all_six_tools_without_a_menu() {
    for chat_w in [290.0_f32, 320.0, 440.0, 652.0, 1200.0] {
        let bar = composer_bar_layout(tool_row_for_chat(chat_w), None);
        assert_eq!(bar.tools.visible, COMPOSER_TOOLS_DISPLAY_ORDER.to_vec(), "chat {chat_w}");
        assert!(bar.tools.overflowed.is_empty());
    }
}

#[test]
fn tools_and_send_always_fit_one_row() {
    let mut chat_w = 240.0_f32;
    while chat_w <= 700.0 {
        let row_w = tool_row_for_chat(chat_w);
        for label in [None, Some(75.0_f32), Some(115.0)] {
            let bar = composer_bar_layout(row_w, label);
            let send_w = if bar.send_label { label.unwrap() } else { COMPOSER_SEND_ICON_W };
            let used = bar.tools.width() + COMPOSER_TOOL_GAP + send_w;
            assert!(used <= row_w, "chat {chat_w}: {used} > {row_w}");
            assert!(bar.tools.visible.contains(&ComposerTool::Sticker));
            assert_eq!(bar.tools.visible.len() + bar.tools.overflowed.len(), 6);
        }
        chat_w += 2.0;
    }
    let tiny = toolbar_layout(0.0);
    assert_eq!(tiny.visible, vec![ComposerTool::Sticker]);
    assert!(!tiny.show_divider);
    assert_eq!(toolbar_layout(f32::NAN).visible, vec![ComposerTool::Sticker]);
}

#[test]
fn typing_never_moves_a_tool_into_the_menu() {
    let mut row_w = 0.0_f32;
    while row_w <= 700.0 {
        let empty = composer_bar_layout(row_w, None);
        assert!(!empty.send_label);
        assert_eq!(composer_bar_layout(row_w, Some(115.0)).tools, empty.tools, "row {row_w}");
        row_w += 2.0;
    }
    assert!(composer_bar_layout(600.0, Some(115.0)).send_label);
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

#[test]
fn header_title_gets_all_the_room_a_short_tag_leaves() {
    // "Nhóm" is about 40 px wide; the title used to lose a flat 88 px whatever the tag.
    let fit = header_title_fit(220.0, 400.0, 40.0, 8.0);
    assert!(fit.show_tag);
    assert_eq!(fit.title_max_w, 172.0);
}

#[test]
fn header_title_and_tag_never_exceed_the_row() {
    for row in [0.0_f32, 24.0, 100.0, 170.0, 188.0, 220.0, 600.0, f32::NAN] {
        for tag in [40.0_f32, 130.0, f32::INFINITY] {
            let fit = header_title_fit(row, 400.0, tag, 8.0);
            let used = fit.title_max_w + if fit.show_tag { tag + 8.0 } else { 0.0 };
            let room = if row.is_finite() { row } else { 0.0 };
            assert!(used <= room, "row {row}, tag {tag}: {fit:?}");
            assert!(!fit.show_tag || fit.title_max_w >= HEADER_TITLE_MIN_W);
        }
    }
}

#[test]
fn short_header_title_keeps_its_tag_in_a_narrow_row() {
    assert!(header_title_fit(120.0, 60.0, 40.0, 8.0).show_tag);
    assert!(!header_title_fit(100.0, 60.0, 40.0, 8.0).show_tag);
}

const FILTER_TABS: [f32; 5] = [50.0, 70.0, 54.0, 42.0, 56.0];

#[test]
fn filter_tabs_that_fit_have_no_menu() {
    let total = FILTER_TABS.iter().sum::<f32>() + 4.0 * 8.0;
    let fit = filter_tabs_fit(total, &FILTER_TABS, 8.0, 0);
    assert_eq!(fit.visible, vec![0, 1, 2, 3, 4]);
    assert!(fit.overflowed.is_empty());
    // One pixel less: the last tab moves as a whole, it is not cut.
    let fit = filter_tabs_fit(total - 1.0, &FILTER_TABS, 8.0, 0);
    assert_eq!(fit.visible, vec![0, 1, 2, 3]);
    assert_eq!(fit.overflowed, vec![4]);
}

#[test]
fn active_filter_tab_is_never_in_the_menu() {
    // 304 px are needed; without the 42 px tab and with the 24 px menu button, 286.
    let fit = filter_tabs_fit(290.0, &FILTER_TABS, 8.0, 4);
    assert!(fit.visible.contains(&4));
    assert_eq!(fit.overflowed, vec![3]);
    assert_eq!(filter_tabs_fit(f32::NAN, &FILTER_TABS, 8.0, 2).visible, vec![2]);
    assert!(filter_tabs_fit(100.0, &[], 8.0, 0).visible.is_empty());
}

#[test]
fn filter_tabs_and_menu_stay_inside_the_row() {
    for active in 0..FILTER_TABS.len() {
        let mut avail = 110.0_f32;
        while avail <= 400.0 {
            let fit = filter_tabs_fit(avail, &FILTER_TABS, 8.0, active);
            let mut used: f32 = fit.visible.iter().map(|i| FILTER_TABS[*i]).sum::<f32>()
                + (fit.visible.len() - 1) as f32 * 8.0;
            if !fit.overflowed.is_empty() {
                used += FILTER_TABS_MORE_W + 8.0;
            }
            assert!(used <= avail, "avail {avail}, active {active}: {fit:?}");
            assert_eq!(fit.visible.len() + fit.overflowed.len(), FILTER_TABS.len());
            avail += 5.0;
        }
    }
}
