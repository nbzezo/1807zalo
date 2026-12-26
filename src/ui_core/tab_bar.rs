//! How a row of tabs folds its labels away as space runs out.

/// How much text the tabs of a tab bar can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabLabelMode {
    /// Icon and label on every tab.
    Full,
    /// Only the active tab keeps its label; the others show icons with tooltips.
    ActiveOnly,
    /// Icons only, labels in tooltips.
    IconsOnly,
}

/// Height of a tab button.
pub const TAB_HEIGHT: f32 = 34.0;
/// Size of the text of a tab.
pub const TAB_TEXT: f32 = 13.2;
/// Horizontal padding inside one tab button.
pub const TAB_PAD_X: f32 = 14.0;
/// Gap between tab buttons.
pub const TAB_GAP: f32 = 8.0;
/// Width of an icon-only tab button.
pub const TAB_ICON_W: f32 = 40.0;

/// Pick the richest label mode whose total width fits in `avail`.
///
/// `full_widths` are the widths of each tab drawn with icon and label (padding included).
pub fn tab_label_mode(avail: f32, full_widths: &[f32], active: usize) -> TabLabelMode {
    let n = full_widths.len();
    if n == 0 {
        return TabLabelMode::Full;
    }
    let gaps = TAB_GAP * (n.saturating_sub(1)) as f32;
    let full: f32 = full_widths.iter().sum::<f32>() + gaps;
    if full <= avail {
        return TabLabelMode::Full;
    }
    let active_w = full_widths.get(active).copied().unwrap_or(TAB_ICON_W);
    let active_only = active_w + TAB_ICON_W * (n.saturating_sub(1)) as f32 + gaps;
    if active_only <= avail {
        TabLabelMode::ActiveOnly
    } else {
        TabLabelMode::IconsOnly
    }
}
