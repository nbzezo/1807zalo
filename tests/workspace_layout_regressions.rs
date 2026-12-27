//! Regressions for the chat workspace width budget: the chat column keeps `MIN_CHAT_WIDTH`,
//! the Info Drawer docks only when it fits beside it, and the conversation list never shrinks
//! to make room for the drawer.

use zalo_rust::ui_core::workspace_layout::{
    conversation_list_max_width, drawer_docks, drawer_open_after_mode_change, drawer_placement, info_drawer_width,
    sheet_gap, workspace_breakpoints, DrawerPlacement, MAX_CONVERSATION_LIST_WIDTH, MIN_CHAT_WIDTH,
};

const RAIL_COLLAPSED: f32 = 62.0;
const RAIL_LABELED: f32 = 212.0;

#[test]
fn reported_1026px_window_puts_the_drawer_over_the_chat() {
    // Window from the bug report: icon rail, list dragged to 380 px, drawer open.
    let screen = 1026.0;
    let remaining = screen - RAIL_COLLAPSED - 380.0;
    match drawer_placement(screen, remaining, true) {
        DrawerPlacement::Overlay(w) => assert!((w - 277.02).abs() < 0.1, "drawer width {w}"),
        other => panic!("expected overlay, got {other:?}"),
    }
    // The chat behind the overlay keeps the full remaining width.
    assert!(remaining >= MIN_CHAT_WIDTH);
}

#[test]
fn wide_window_docks_the_drawer() {
    let screen = 1400.0;
    let remaining = screen - RAIL_COLLAPSED - 380.0;
    match drawer_placement(screen, remaining, true) {
        DrawerPlacement::Docked(w) => {
            assert_eq!(w, 340.0);
            assert!(remaining - w >= MIN_CHAT_WIDTH);
        }
        other => panic!("expected docked, got {other:?}"),
    }
}

#[test]
fn docking_thresholds_match_the_plan() {
    // Collapsed rail, 380 px list: docks from about 1208 px.
    assert!(!drawer_docks(1206.0, 1206.0 - RAIL_COLLAPSED - 380.0));
    assert!(drawer_docks(1210.0, 1210.0 - RAIL_COLLAPSED - 380.0));
    // Labeled source list (212 px): docks from about 1372 px.
    assert!(!drawer_docks(1370.0, 1370.0 - RAIL_LABELED - 380.0));
    assert!(drawer_docks(1374.0, 1374.0 - RAIL_LABELED - 380.0));
}

#[test]
fn closed_drawer_is_hidden() {
    assert_eq!(drawer_placement(1400.0, 958.0, false), DrawerPlacement::Hidden);
    assert_eq!(drawer_placement(700.0, 400.0, false), DrawerPlacement::Hidden);
}

#[test]
fn a_docked_drawer_never_squeezes_the_chat_below_the_minimum() {
    let mut screen = 480.0_f32;
    while screen <= 2560.0 {
        for rail in [52.0_f32, RAIL_COLLAPSED, RAIL_LABELED] {
            let list_min = (screen * 0.28).clamp(200.0, 240.0);
            let list_max = conversation_list_max_width(screen, rail, list_min);
            let mut list = list_min;
            while list <= list_max {
                let remaining = screen - rail - list;
                match drawer_placement(screen, remaining, true) {
                    DrawerPlacement::Docked(w) => {
                        let chat = remaining - w;
                        assert!(
                            chat >= MIN_CHAT_WIDTH,
                            "screen={screen} rail={rail} list={list}: chat {chat}"
                        );
                        assert!(rail + list + w + chat <= screen + 1e-3);
                    }
                    DrawerPlacement::Overlay(w) => {
                        assert!(w > 0.0 && w <= 340.0);
                    }
                    DrawerPlacement::Hidden => panic!("open drawer reported hidden"),
                }
                list += 10.0;
            }
        }
        screen += 10.0;
    }
}

#[test]
fn opening_the_drawer_never_changes_the_list_width() {
    // The list bound does not depend on the drawer at all.
    for screen in [880.0_f32, 1026.0, 1208.0, 1400.0, 1920.0] {
        let min_w = (screen * 0.28).clamp(200.0, 240.0);
        let bound = conversation_list_max_width(screen, RAIL_COLLAPSED, min_w);
        let remaining = screen - RAIL_COLLAPSED - bound;
        let _ = drawer_placement(screen, remaining, true);
        assert_eq!(bound, conversation_list_max_width(screen, RAIL_COLLAPSED, min_w));
    }
}

#[test]
fn list_bound_keeps_the_chat_minimum_when_the_window_allows_it() {
    for screen in [880.0_f32, 1026.0, 1280.0, 1600.0, 2560.0] {
        let min_w = (screen * 0.28).clamp(200.0, 240.0);
        let bound = conversation_list_max_width(screen, RAIL_COLLAPSED, min_w);
        assert!(bound <= MAX_CONVERSATION_LIST_WIDTH);
        assert!(bound >= min_w);
        if screen - RAIL_COLLAPSED - min_w >= MIN_CHAT_WIDTH {
            assert!(screen - RAIL_COLLAPSED - bound >= MIN_CHAT_WIDTH - 1e-3, "screen {screen}");
        }
    }
    // 1026 px window from the report: the list may grow to 420 px, leaving 544 px of chat.
    assert_eq!(conversation_list_max_width(1026.0, RAIL_COLLAPSED, 240.0), 420.0);
}

#[test]
fn list_bound_never_inverts_on_tiny_or_broken_input() {
    assert_eq!(conversation_list_max_width(480.0, 52.0, 200.0), 200.0);
    assert_eq!(conversation_list_max_width(f32::NAN, 52.0, 200.0), 200.0);
    assert_eq!(conversation_list_max_width(600.0, 62.0, f32::NAN), 98.0);
}

#[test]
fn drawer_width_stays_in_range() {
    for screen in [0.0_f32, -5.0, f32::NAN, 300.0, 480.0, 879.0, 880.0, 1026.0, 3000.0] {
        let w = info_drawer_width(screen);
        assert!((240.0..=340.0).contains(&w), "screen {screen}: {w}");
    }
    assert_eq!(info_drawer_width(1026.0), (1026.0_f32 * 0.27).max(276.0));
}

#[test]
fn shrinking_to_overlay_closes_the_drawer_but_keeps_the_saved_choice() {
    // Docked and open, window shrinks: close instead of covering the chat.
    assert!(!drawer_open_after_mode_change(Some(false), true, true, true));
    // Widening back restores the saved preference.
    assert!(drawer_open_after_mode_change(Some(true), false, false, true));
    assert!(!drawer_open_after_mode_change(Some(true), false, false, false));
    // An overlay the user opened stays open when the drawer can dock again.
    assert!(drawer_open_after_mode_change(Some(true), false, true, false));
}

#[test]
fn launch_never_opens_the_drawer_over_the_chat() {
    assert!(!drawer_open_after_mode_change(None, true, true, true));
    assert!(drawer_open_after_mode_change(None, false, true, true));
    assert!(!drawer_open_after_mode_change(None, false, false, false));
}

#[test]
fn no_mode_change_keeps_the_current_state() {
    for open in [true, false] {
        assert_eq!(drawer_open_after_mode_change(Some(true), true, open, !open), open);
        assert_eq!(drawer_open_after_mode_change(Some(false), false, open, !open), open);
    }
}

#[test]
fn only_the_depth_style_leaves_room_around_the_sheet_and_not_in_a_narrow_window() {
    let gap = |is_deep, width| sheet_gap(is_deep, workspace_breakpoints(width, false, false));
    assert_eq!([480.0, 619.0, 620.0, 1920.0].map(|width| gap(true, width)), [0.0, 0.0, 8.0, 8.0]);
    assert_eq!([480.0, 1920.0].map(|width| gap(false, width)), [0.0; 2]);
}
