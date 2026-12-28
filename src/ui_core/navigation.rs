//! Keyboard navigation between conversations (UI/UX plan, wave 3, PR-7): the shortcut table,
//! previous/next selection and the "Chuyển nhanh" (Ctrl+K) matcher. Pure logic, no UI framework
//! dependency, so `tests/font_icon_and_shortcut_regressions.rs` can check it directly.

/// Step direction through the visible conversation list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Prev,
    Next,
}

/// One keyboard shortcut and what it does, for the Ctrl+/ cheat sheet and collision checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// Key combination as shown to the user (`Ctrl` reads `Cmd` on macOS).
    pub keys: &'static str,
    /// Vietnamese description shown in the cheat sheet.
    pub action: &'static str,
}

/// Shortcuts that existed before PR-7; new ones must not reuse them.
pub const EXISTING_SHORTCUTS: [&str; 12] = [
    "Ctrl+Q", "Ctrl+L", "Ctrl+P", "Ctrl+F", "Alt+A", "Ctrl+Shift+A", "Ctrl+Shift+X", "Esc",
    "Ctrl+Shift+P", "Enter", "Shift+Enter", "Alt+Enter",
];

/// Navigation shortcuts added in PR-7.
pub const NAVIGATION_SHORTCUTS: [Shortcut; 5] = [
    Shortcut { keys: "Ctrl+K", action: "Chuyển nhanh tới hội thoại" },
    Shortcut { keys: "Alt+↑ / Alt+↓", action: "Hội thoại trước / sau" },
    Shortcut { keys: "Alt+Shift+↑ / Alt+Shift+↓", action: "Hội thoại chưa đọc trước / sau" },
    Shortcut { keys: "Esc", action: "Đóng cửa sổ nổi → bảng thông tin → hộp tìm kiếm" },
    Shortcut { keys: "Ctrl+/", action: "Bảng phím tắt" },
];

/// Ctrl+1..6 page shortcut (P9b, U8); `Cmd` on macOS.
pub const PAGE_SHORTCUT: Shortcut = Shortcut {
    keys: "Ctrl+1 … Ctrl+6",
    action: "Chuyển trang: Tin nhắn, Cloud, Danh bạ, Nhật ký, Ghi chú, Công việc",
};

/// Plain ↑/↓ through the conversation list (see [`bare_arrow_steps_allowed`]).
pub const BARE_ARROW_SHORTCUT: Shortcut = Shortcut {
    keys: "↑ / ↓",
    action: "Hội thoại trước / sau (khi không gõ trong ô nhập)",
};

/// Every shortcut listed in the Ctrl+/ cheat sheet.
pub const CHEAT_SHEET: [Shortcut; 16] = [
    Shortcut { keys: "Ctrl+K", action: "Chuyển nhanh tới hội thoại" },
    PAGE_SHORTCUT,
    Shortcut { keys: "Ctrl+J", action: "Thêm công việc nhanh (gắn hội thoại đang mở)" },
    BARE_ARROW_SHORTCUT,
    Shortcut { keys: "Alt+↑ / Alt+↓", action: "Hội thoại trước / sau (cả khi đang gõ)" },
    Shortcut { keys: "Alt+Shift+↑ / Alt+Shift+↓", action: "Hội thoại chưa đọc trước / sau" },
    Shortcut { keys: "Ctrl+F", action: "Tìm trong hội thoại" },
    Shortcut { keys: "Enter", action: "Gửi tin nhắn (hoặc Ctrl+Enter, tuỳ Cài đặt)" },
    Shortcut { keys: "Shift+Enter / Alt+Enter", action: "Xuống dòng" },
    Shortcut { keys: "Alt+A", action: "Chụp màn hình" },
    Shortcut { keys: "Ctrl+L", action: "Khoá ứng dụng" },
    Shortcut { keys: "Ctrl+Shift+P", action: "Cài đặt quyền riêng tư" },
    Shortcut { keys: "Ctrl+Shift+N", action: "Ghi nhanh một ghi chú ở mọi màn hình" },
    Shortcut { keys: "Esc", action: "Đóng cửa sổ nổi → bảng thông tin → hộp tìm kiếm" },
    Shortcut { keys: "Ctrl+/", action: "Bảng phím tắt" },
    Shortcut { keys: "Ctrl+Q", action: "Thoát" },
];

/// Title of the Ctrl+/ cheat sheet window.
pub const CHEAT_SHEET_TITLE: &str = "Phím tắt";
/// Title and hint of the Ctrl+K quick switcher.
pub const QUICK_SWITCH_TITLE: &str = "Chuyển nhanh";
pub const QUICK_SWITCH_HINT: &str = "Gõ tên hội thoại (không dấu cũng được)…";
/// Most results the quick switcher lists.
pub const QUICK_SWITCH_LIMIT: usize = 8;

/// Position (in the visible list of `count` rows) to move to from `current`. `unread_only`
/// skips rows for which `is_unread(pos)` is false. Stops at the ends (no wrap-around), so
/// holding the key never cycles; returns `None` when nothing qualifies in that direction.
/// With no current row, `Next` picks the first match and `Prev` the last.
pub fn next_conversation(
    count: usize,
    current: Option<usize>,
    direction: Direction,
    unread_only: bool,
    is_unread: impl Fn(usize) -> bool,
) -> Option<usize> {
    let qualifies = |pos: usize| !unread_only || is_unread(pos);
    match (direction, current.filter(|&c| c < count)) {
        (Direction::Next, Some(c)) => (c + 1..count).find(|&p| qualifies(p)),
        (Direction::Prev, Some(c)) => (0..c).rev().find(|&p| qualifies(p)),
        (Direction::Next, None) => (0..count).find(|&p| qualifies(p)),
        (Direction::Prev, None) => (0..count).rev().find(|&p| qualifies(p)),
    }
}

/// Indices of `names` matching `query`, best first, at most `limit`. Matching ignores case and
/// Vietnamese diacritics ("ha long" finds "Hạ Long"); every query word must appear. Names that
/// start with the query rank first, then names whose words start with the query words, then
/// other matches (see [`crate::vn_search::NameQuery::rank`]); ties keep the input order (the sidebar's recency order). An empty query matches nothing.
pub fn quick_switch_matches(query: &str, names: &[&str], limit: usize) -> Vec<usize> {
    let query = crate::vn_search::NameQuery::new(query);
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut scored: Vec<(u8, usize)> = names
        .iter()
        .enumerate()
        .filter_map(|(idx, name)| Some((query.rank(name)?, idx)))
        .collect();
    scored.sort_by_key(|&(rank, idx)| (rank, idx));
    scored.into_iter().take(limit).map(|(_, idx)| idx).collect()
}

pub use crate::vn_search::fold_vn_search;

/// Top-level page of the chat workspace, in Ctrl+1..6 order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Messages,
    Cloud,
    Contacts,
    Feed,
    Notes,
    Tasks,
}

/// Page for Ctrl+`digit`. Numbers are fixed so they stay memorable; with the feed turned off
/// Ctrl+4 does nothing instead of shifting the later pages.
pub fn page_for_digit(digit: u8, feed_enabled: bool) -> Option<Page> {
    match digit {
        1 => Some(Page::Messages),
        2 => Some(Page::Cloud),
        3 => Some(Page::Contacts),
        4 if feed_enabled => Some(Page::Feed),
        5 => Some(Page::Notes),
        6 => Some(Page::Tasks),
        _ => None,
    }
}

/// Whether Alt(+Shift)+↑/↓ and Esc-clears-search act on `page`. The Tasks page owns its arrow
/// and Esc keys; elsewhere the conversation list keeps them as before.
pub fn thread_steps_allowed(page: Page) -> bool {
    page != Page::Tasks
}

/// Width of the left navigation column for the current breakpoint.
pub fn left_nav_width(wide_nav: bool, is_narrow_w: bool) -> f32 {
    if wide_nav {
        212.0
    } else if is_narrow_w {
        52.0
    } else {
        62.0
    }
}

/// Column width while the nav slides between the icon rail (`t = 0`) and the source list (`t = 1`).
pub fn animated_left_nav_width(t: f32, is_narrow_w: bool) -> f32 {
    let t = if t.is_finite() { t.max(0.0).clamp(0.0, 1.0) } else { 1.0 };
    let rail = left_nav_width(false, is_narrow_w);
    let wide = left_nav_width(true, is_narrow_w);
    (rail + (wide - rail) * t).round()
}

/// Whether plain ↑/↓ (no modifier) step through the conversation list. Only beside a
/// conversation (Messages and Cloud), as other pages use the keys themselves, with no overlay or popup open, and only while no text field owns the keyboard, so the
/// caret in the composer, a search box or a rename field keeps its arrow keys. The sidebar
/// search field is the exception: it is a single line, so ↑/↓ walk its results.
pub fn bare_arrow_steps_allowed(
    page: Page,
    overlay_open: bool,
    keyboard_owned: bool,
    sidebar_search_focused: bool,
) -> bool {
    matches!(page, Page::Messages | Page::Cloud) && !overlay_open && (sidebar_search_focused || !keyboard_owned)
}
