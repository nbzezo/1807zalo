//! Widths of the main window's columns and of the filter tabs above the conversation list.

use super::control_metrics::MIN_HIT_TARGET;

/// Narrowest chat column the workspace keeps when the Info Drawer docks beside it.
///
/// At this width a bubble (72 % of the column) still reaches about 300 px and the composer
/// toolbar fits on one row.
pub const MIN_CHAT_WIDTH: f32 = 440.0;
/// Upper bound for the user-resizable conversation list.
pub const MAX_CONVERSATION_LIST_WIDTH: f32 = 420.0;

/// Widest the conversation list may be dragged while the chat keeps [`MIN_CHAT_WIDTH`].
///
/// Never returns less than `list_min_w`, so on small windows the list keeps its minimum and the
/// chat takes what is left.
pub fn conversation_list_max_width(screen_w: f32, rail_w: f32, list_min_w: f32) -> f32 {
    let min_w = if list_min_w.is_finite() { list_min_w.max(0.0) } else { 0.0 };
    let room = screen_w - rail_w - MIN_CHAT_WIDTH;
    if !room.is_finite() {
        return min_w;
    }
    room.min(MAX_CONVERSATION_LIST_WIDTH).max(min_w)
}

/// Width breakpoints of the chat workspace for one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceBreakpoints {
    /// Narrower than 880 pt: the navigation stays an icon rail.
    pub is_compact_w: bool,
    /// Narrower than 620 pt: the tightest layout.
    pub is_narrow_w: bool,
    /// The conversation list shows as a 68 pt rail of avatars.
    pub sidebar_is_rail: bool,
    /// The user collapsed the labeled navigation on a window wide enough to expand it.
    pub nav_can_expand: bool,
    /// The labeled navigation should be shown (target of its slide animation).
    pub wide_target: bool,
}

/// Breakpoints for `screen_w`, given the user's collapse choices for the list and navigation.
pub fn workspace_breakpoints(screen_w: f32, sidebar_collapsed: bool, nav_collapsed: bool) -> WorkspaceBreakpoints {
    let is_compact_w = screen_w < 880.0;
    let is_narrow_w = screen_w < 620.0;
    WorkspaceBreakpoints {
        is_compact_w,
        is_narrow_w,
        sidebar_is_rail: is_narrow_w || sidebar_collapsed,
        nav_can_expand: !is_compact_w && nav_collapsed,
        wide_target: !is_compact_w && !nav_collapsed,
    }
}

/// Corner radius of the sheet that holds the contents in the depth style.
pub const SHEET_RADIUS: f32 = 12.0;

/// Room between that sheet and the right and bottom edges of the window. A narrow window has none
/// to spare, and the sheet then fills it with square corners.
pub fn sheet_gap(is_deep: bool, breakpoints: WorkspaceBreakpoints) -> f32 {
    if is_deep && !breakpoints.is_narrow_w {
        8.0
    } else {
        0.0
    }
}

/// Panel id and width limits of the conversation list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConversationSidebarWidths {
    /// The rail and the full list use separate panel ids so each keeps its own width.
    pub id: &'static str,
    pub min_w: f32,
    /// Never below `min_w`.
    pub max_w: f32,
    pub default_w: f32,
}

/// Width limits of the conversation list beside a navigation `left_rail_w` pt wide.
pub fn conversation_sidebar_widths(
    screen_w: f32,
    sidebar_is_rail: bool,
    left_rail_w: f32,
) -> ConversationSidebarWidths {
    let (id, min_w, max_w) = if sidebar_is_rail {
        ("conversation_sidebar_narrow", 68.0_f32, 68.0_f32)
    } else {
        let min_w = (screen_w * 0.28).clamp(200.0, 240.0);
        let max_w = conversation_list_max_width(screen_w, left_rail_w, min_w);
        ("conversation_sidebar", min_w, max_w)
    };
    let safe_max_w = max_w.max(min_w);
    let default_w = if sidebar_is_rail { 68.0_f32 } else { (screen_w * 0.30).clamp(min_w, safe_max_w) };
    ConversationSidebarWidths { id, min_w, max_w: safe_max_w, default_w }
}

/// Width of the "…" button that ends the conversation filter tabs.
pub const FILTER_TABS_MORE_W: f32 = MIN_HIT_TARGET;

/// Conversation filter tabs drawn on the row and the ones listed in the "…" menu, as indices
/// into the widths given, both in display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterTabsFit {
    pub visible: Vec<usize>,
    pub overflowed: Vec<usize>,
}

/// Choose which filter tabs fit whole in `avail_w`. Tabs leave from the end of the row, but the
/// `active` one always stays, so the current filter is never hidden in the menu.
pub fn filter_tabs_fit(avail_w: f32, widths: &[f32], gap: f32, active: usize) -> FilterTabsFit {
    let avail_w = if avail_w.is_finite() { avail_w } else { 0.0 };
    let mut visible: Vec<usize> = (0..widths.len()).collect();
    let mut overflowed: Vec<usize> = Vec::new();
    loop {
        let tabs_w: f32 = visible.iter().filter_map(|i| widths.get(*i)).sum();
        let more_w = if overflowed.is_empty() { 0.0 } else { FILTER_TABS_MORE_W + gap };
        let used = tabs_w + visible.len().saturating_sub(1) as f32 * gap + more_w;
        if used <= avail_w {
            break;
        }
        let Some(last) = visible.iter().rposition(|i| *i != active) else { break };
        overflowed.insert(0, visible.remove(last));
    }
    FilterTabsFit { visible, overflowed }
}

/// Font size of the filter tabs and the gap between them, for a row `avail_w` wide. `split` is the
/// priority inbox, which has one tab more.
pub fn filter_tab_metrics(avail_w: f32, split: bool) -> (f32, f32) {
    match (split, avail_w) {
        (true, w) if w < 225.0 => (11.5, 5.0),
        (true, w) if w < 275.0 => (12.0, 7.0),
        (true, w) if w < 320.0 => (12.5, 8.0),
        (true, _) => (12.5, 12.0),
        (false, w) if w < 280.0 => (12.5, 10.0),
        (false, _) => (12.5, 14.0),
    }
}

/// Room for the filter tabs in a row `avail_w` wide; the number of pinned conversations follows
/// them when there is one.
pub fn filter_tabs_room(avail_w: f32, has_pinned: bool) -> f32 {
    if has_pinned {
        (avail_w - 64.0).max(120.0)
    } else {
        avail_w
    }
}

/// Minimum width the detail pane keeps while the list stays docked beside it.
pub const MIN_DETAIL_WIDTH: f32 = 380.0;
/// Narrowest list width that still fits avatars, names and subtitles.
pub const MIN_LIST_WIDTH: f32 = 220.0;

/// Placement of a page's list pane for the width left after the navigation rail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ListPane {
    /// The list docks beside the content at this width.
    Docked(f32),
    /// The window is too narrow: the list hides behind a toggle button.
    Collapsed,
}

/// Decide how the list pane fits into `content_w` pixels, preferring `preferred_w`.
pub fn list_pane_for_width(content_w: f32, preferred_w: f32) -> ListPane {
    if !content_w.is_finite() || content_w <= 0.0 {
        return ListPane::Collapsed;
    }
    let preferred = preferred_w.max(MIN_LIST_WIDTH);
    if content_w >= preferred + MIN_DETAIL_WIDTH {
        ListPane::Docked(preferred)
    } else if content_w >= MIN_LIST_WIDTH + MIN_DETAIL_WIDTH {
        ListPane::Docked((content_w - MIN_DETAIL_WIDTH).max(MIN_LIST_WIDTH).min(preferred))
    } else {
        ListPane::Collapsed
    }
}

/// Width of a centred reading column inside `avail` pixels with `pad` on each side.
pub fn reading_column_width(avail: f32, pad: f32, max_w: f32) -> f32 {
    if !avail.is_finite() || avail <= 0.0 {
        return max_w.clamp(0.0, 320.0);
    }
    (avail - pad * 2.0).max(avail.min(240.0)).min(max_w)
}

/// Where the conversation Info Drawer is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawerPlacement {
    /// The drawer is closed.
    Hidden,
    /// The drawer docks to the right of the chat column at this width.
    Docked(f32),
    /// Not enough room to dock: the drawer slides over the chat at this width.
    Overlay(f32),
}

/// Width of the Info Drawer for a window `screen_w` pixels wide.
pub fn info_drawer_width(screen_w: f32) -> f32 {
    if !screen_w.is_finite() || screen_w <= 0.0 {
        return 240.0;
    }
    if screen_w < 880.0 {
        (screen_w * 0.85).clamp(240.0, 340.0)
    } else {
        (screen_w * 0.27).clamp(276.0, 340.0)
    }
}

/// Decide how the Info Drawer fits once the left panels have taken their width.
///
/// `remaining_w` is the width left for the chat column and the drawer together, i.e. after the
/// navigation rail and the conversation list. The list never shrinks to make room: when docking
/// would leave the chat narrower than [`MIN_CHAT_WIDTH`], the drawer becomes an overlay.
pub fn drawer_placement(screen_w: f32, remaining_w: f32, open: bool) -> DrawerPlacement {
    let drawer_w = info_drawer_width(screen_w);
    if !open {
        return DrawerPlacement::Hidden;
    }
    if remaining_w.is_finite() && remaining_w - drawer_w >= MIN_CHAT_WIDTH {
        DrawerPlacement::Docked(drawer_w)
    } else {
        DrawerPlacement::Overlay(drawer_w)
    }
}

/// Whether an open Info Drawer would dock for this layout (independent of its open state).
pub fn drawer_docks(screen_w: f32, remaining_w: f32) -> bool {
    matches!(
        drawer_placement(screen_w, remaining_w, true),
        DrawerPlacement::Docked(_)
    )
}

/// Open state of the Info Drawer after a frame in which its placement mode may have changed.
///
/// - `prev_overlay`: the mode of the previous frame (`None` on the first frame).
/// - `now_overlay`: whether the drawer would be an overlay this frame.
/// - `open_now`: the current open state; `saved_open`: the user's saved docked preference.
///
/// Shrinking the window from docked to overlay closes the drawer instead of covering the chat
/// (the saved preference is kept). Widening back to docked restores the saved preference. On
/// the first frame an overlay starts closed, so a saved "open" never covers the chat at launch.
pub fn drawer_open_after_mode_change(
    prev_overlay: Option<bool>,
    now_overlay: bool,
    open_now: bool,
    saved_open: bool,
) -> bool {
    match (prev_overlay, now_overlay) {
        (None, true) => false,
        (None, false) => open_now,
        (Some(false), true) => false,
        (Some(true), false) => open_now || saved_open,
        _ => open_now,
    }
}
