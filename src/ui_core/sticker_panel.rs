//! Size and wording of the sticker panel, and the emoji it offers.

use std::time::Duration;

/// The server is asked for stickers that fit the text once typing paused this long.
pub const SUGGEST_PAUSE: Duration = Duration::from_millis(145);
/// Pause in typing before the text in the search is looked up.
pub const SEARCH_PAUSE: Duration = Duration::from_millis(200);
/// Space between the pictures of the panel.
const GAP: f32 = 8.0;
/// Panels at least this wide show more in a row.
const WIDE: f32 = 490.0;
const MEDIUM: f32 = 330.0;

pub const SEARCH_HINT: &str = "Tìm nhãn dán (xin chào, cảm ơn, buồn…)";
pub const STORE_HINT: &str = "Tìm trong kho nhãn dán Zalo (VD: Zapy, Mèo, Tết…)";
pub const SEARCHING: &str = "Đang tìm nhãn dán phù hợp…";
pub const NOTHING_FOUND: &str = "Nhập từ khóa hoặc chọn gợi ý phía trên để tìm nhãn dán Zalo.";
pub const PACK_LOADING: &str = "Đang tải bộ nhãn dán từ máy chủ Zalo…";
pub const PACK_FAILED: &str = "Không tải được bộ nhãn dán này.";
pub const STORE_LOADING: &str = "Đang tải danh mục Kho Nhãn Dán Zalo…";
pub const STORE_FAILED: &str = "Không tải được danh mục Kho Nhãn Dán Zalo.";
pub const NO_PACK_FOUND: &str = "Không tìm thấy bộ nhãn phù hợp.";
pub const SUGGESTED_HINT: &str = "Bấm để gửi nhãn dán (hoặc dùng phím ↑ ← → Enter)";

/// Place and size of the panel above the message box, and of its grid of stickers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StickerPanel {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub cols: usize,
    pub cell: f32,
    pub gap: f32,
}

impl StickerPanel {
    /// Fit the panel into a window of this size, over a message box whose upper left corner is at
    /// `composer`.
    pub fn fit((screen_w, screen_h): (f32, f32), composer: (f32, f32), expanded: bool) -> Self {
        let (width, height): (f32, f32) = if expanded { (540.0, 468.0) } else { (384.0, 408.0) };
        let width = width.min((screen_w - 16.0).max(260.0));
        let height = height.min((composer.1.min(screen_h) - 50.0).max(220.0));
        let left = composer.0.min(screen_w - 8.0 - width).max(8.0);
        let top = (composer.1 - 6.0 - height).max(44.0);
        let cols = if width >= WIDE {
            6
        } else if width >= MEDIUM {
            4
        } else {
            3
        };
        let between = GAP * (cols - 1) as f32;
        let cell = (((width - 28.0).max(180.0) - between - 8.0) / cols as f32).clamp(52.0, 82.0);
        Self { left, top, width, height, cols, cell, gap: GAP }
    }
}

/// How many emoji a row of a panel `panel` wide has, and their side in a grid `inner` wide.
pub fn emoji_grid(panel: f32, inner: f32, gap: f32) -> (usize, f32) {
    let cols = if panel >= WIDE {
        10
    } else if panel >= MEDIUM {
        8
    } else {
        6
    };
    let side = (inner.max(180.0) - gap * (cols - 1) as f32 - 8.0) / cols as f32;
    (cols, side.clamp(32.0, 44.0))
}

/// How many cards of packs a row of the store has, and their width.
pub fn store_grid(panel: f32, inner: f32, gap: f32) -> (usize, f32) {
    let cols = if panel >= WIDE { 2 } else { 1 };
    let width = (inner.max(200.0) - gap * (cols - 1) as f32 - 8.0) / cols as f32;
    (cols, width.max(160.0))
}

/// Emoji by group.
pub const EMOJI_CATEGORIES: &[(&str, &[&str])] = &[
    (
        "Cảm xúc",
        &[
            "😀", "😃", "😄", "😁", "😆", "😅", "😂", "🤣", "😊", "😇", "🙂", "🙃", "😉", "😌", "😍", "🥰", "😘", "😗",
            "😙", "😋", "😛", "😜", "🤪", "🤨", "🧐", "🤓", "😎", "🥳", "😏", "😒", "😞", "😔", "😢", "😭", "😡", "🤔",
        ],
    ),
    (
        "Cử chỉ & Tim",
        &[
            "👍", "👎", "👌", "✌️", "🤞", "🤟", "🤘", "👏", "🙌", "🙏", "🤝", "👋", "💪", "🫡", "🫶", "❤️", "🧡", "💛",
            "💚", "💙", "💜", "🔥", "✨", "💯",
        ],
    ),
    (
        "Động vật & Đồ ăn",
        &[
            "🐱", "🐶", "🐭", "🐹", "🐰", "🦊", "🐻", "🐼", "🐸", "🐥", "🌸", "🌹", "🍀", "🌈", "☕", "🧋", "🍺", "🍰",
            "🍕", "🍜", "🍙", "🍓", "🍉", "🍊",
        ],
    ),
    (
        "Công việc",
        &[
            "✅", "❌", "⭐", "🎉", "🎊", "🚀", "💡", "📌", "📎", "📝", "📅", "⏰", "💻", "📱", "🎧", "📷", "🔍", "🔒",
            "🔔", "💬", "⚡", "🏆", "🎯", "💼",
        ],
    ),
];
