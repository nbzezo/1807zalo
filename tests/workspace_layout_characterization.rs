//! P8 characterization: the chat workspace breakpoints and conversation-list widths, moved out
//! of `render_chat_workspace` into `ui_core::workspace_layout`, give the same values as the inline code
//! they replaced. `old_*` below are verbatim copies of that inline code (main @ ac14394).

use zalo_rust::ui_core::workspace_layout::{
    conversation_list_max_width, conversation_sidebar_widths, workspace_breakpoints,
    ConversationSidebarWidths, WorkspaceBreakpoints,
};

fn old_breakpoints(screen_w: f32, sidebar_collapsed: bool, nav_collapsed: bool) -> WorkspaceBreakpoints {
    let is_compact_w = screen_w < 880.0;
    let is_narrow_w = screen_w < 620.0;
    let sidebar_is_rail = is_narrow_w || sidebar_collapsed;
    let nav_can_expand = !is_compact_w && nav_collapsed;
    let wide_target = !is_compact_w && !nav_collapsed;
    WorkspaceBreakpoints { is_compact_w, is_narrow_w, sidebar_is_rail, nav_can_expand, wide_target }
}

fn old_sidebar(screen_w: f32, sidebar_is_rail: bool, left_rail_w: f32) -> ConversationSidebarWidths {
    let (sidebar_id, sidebar_min_w, sidebar_max_w) = if sidebar_is_rail {
        ("conversation_sidebar_narrow", 68.0_f32, 68.0_f32)
    } else {
        let min_w = (screen_w * 0.28).clamp(200.0, 240.0);
        let max_w = conversation_list_max_width(screen_w, left_rail_w, min_w);
        ("conversation_sidebar", min_w, max_w)
    };
    let sidebar_safe_max_w = sidebar_max_w.max(sidebar_min_w);
    let sidebar_default_w = if sidebar_is_rail {
        68.0_f32
    } else {
        (screen_w * 0.30).clamp(sidebar_min_w, sidebar_safe_max_w)
    };
    ConversationSidebarWidths {
        id: sidebar_id,
        min_w: sidebar_min_w,
        max_w: sidebar_safe_max_w,
        default_w: sidebar_default_w,
    }
}

fn widths() -> impl Iterator<Item = f32> {
    (0..=2400).step_by(7).map(|w| w as f32).chain([619.9, 620.0, 879.9, 880.0, 0.0, 1.0])
}

#[test]
fn breakpoints_match_the_inline_rules_for_every_width_and_choice() {
    for w in widths() {
        for sidebar_collapsed in [false, true] {
            for nav_collapsed in [false, true] {
                assert_eq!(
                    workspace_breakpoints(w, sidebar_collapsed, nav_collapsed),
                    old_breakpoints(w, sidebar_collapsed, nav_collapsed),
                    "w={w} sidebar_collapsed={sidebar_collapsed} nav_collapsed={nav_collapsed}"
                );
            }
        }
    }
}

#[test]
fn sidebar_widths_match_the_inline_rules() {
    for w in widths() {
        for rail in [false, true] {
            for left_rail_w in [52.0_f32, 62.0, 120.0, 220.0] {
                assert_eq!(
                    conversation_sidebar_widths(w, rail, left_rail_w),
                    old_sidebar(w, rail, left_rail_w),
                    "w={w} rail={rail} left_rail_w={left_rail_w}"
                );
            }
        }
    }
}

#[test]
fn breakpoint_edges() {
    let b = workspace_breakpoints(619.9, false, false);
    assert!(b.is_narrow_w && b.is_compact_w && b.sidebar_is_rail && !b.wide_target);
    let b = workspace_breakpoints(620.0, false, false);
    assert!(!b.is_narrow_w && b.is_compact_w && !b.sidebar_is_rail);
    let b = workspace_breakpoints(880.0, false, true);
    assert!(!b.is_compact_w && b.nav_can_expand && !b.wide_target);
    let b = workspace_breakpoints(880.0, true, false);
    assert!(b.sidebar_is_rail && b.wide_target && !b.nav_can_expand);
}

#[test]
fn rail_sidebar_is_fixed_at_68() {
    let s = conversation_sidebar_widths(400.0, true, 62.0);
    assert_eq!(s.id, "conversation_sidebar_narrow");
    assert_eq!((s.min_w, s.max_w, s.default_w), (68.0, 68.0, 68.0));
}

#[test]
fn small_window_keeps_list_minimum_and_max_never_below_min() {
    let s = conversation_sidebar_widths(700.0, false, 62.0);
    assert_eq!(s.id, "conversation_sidebar");
    assert_eq!(s.min_w, 200.0);
    assert!(s.max_w >= s.min_w);
    assert_eq!(s.default_w, s.min_w.max(210.0_f32.min(s.max_w)));
}
