//! Width-driven layout rules shared by the secondary pages (Nhật ký, Danh bạ) and tab bars.
//!
//! The pages follow a master–detail pattern: on wide windows the list docks beside the
//! content, on medium windows it shrinks, and on narrow windows it collapses behind a
//! toggle and opens full-width in place of the content. Tab bars drop their labels to
//! icons (with tooltips) before they would ever overflow and get clipped.

use super::theme::ResponseA11yExt;
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Pos2, Rect, CornerRadius, Sense, Stroke, Ui, Vec2,
};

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

/// Narrowest chat column the workspace keeps when the Info Drawer docks beside it.
///
/// At this width a bubble (72 % of the column) still reaches about 300 px and the composer
/// toolbar fits on one row.
pub const MIN_CHAT_WIDTH: f32 = 440.0;
/// Upper bound for the user-resizable conversation list.
pub const MAX_CONVERSATION_LIST_WIDTH: f32 = 420.0;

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
pub fn workspace_breakpoints(
    screen_w: f32,
    sidebar_collapsed: bool,
    nav_collapsed: bool,
) -> WorkspaceBreakpoints {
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
    let default_w = if sidebar_is_rail {
        68.0_f32
    } else {
        (screen_w * 0.30).clamp(min_w, safe_max_w)
    };
    ConversationSidebarWidths { id, min_w, max_w: safe_max_w, default_w }
}

/// Smallest floating detail window (task or note editor).
pub const MIN_FLOATING_PANE: Vec2 = Vec2::new(380.0, 320.0);

/// Where a floating detail window sits inside the page area (the window minus the navigation
/// rail), `pad` away from its edges.
///
/// `saved` is the window's last rect: it keeps its place and size, shrunk to `max_width` and
/// moved back inside the page, so a window dragged wide or across the rail comes back in
/// bounds. Without a usable `saved` rect the window takes `preferred` size, centered.
pub fn floating_pane_rect(page: Rect, pad: f32, saved: Option<Rect>, preferred: Vec2, max_width: f32) -> Rect {
    let bounds = page.shrink(pad.max(0.0));
    if !(bounds.width() > 0.0 && bounds.height() > 0.0) {
        return page;
    }
    let max = Vec2::new(if max_width.is_finite() { max_width.min(bounds.width()) } else { bounds.width() }, bounds.height());
    let fit = |size: Vec2| size.min(max).max(MIN_FLOATING_PANE.min(max));
    let usable = saved.filter(|rect| rect.is_finite() && rect.width() > 0.0 && rect.height() > 0.0);
    match usable {
        Some(rect) => {
            let size = fit(rect.size());
            let x = rect.min.x.min(bounds.max.x - size.x).max(bounds.min.x);
            let y = rect.min.y.min(bounds.max.y - size.y).max(bounds.min.y);
            Rect::from_min_size(Pos2::new(x, y), size)
        }
        None => {
            let size = fit(if preferred.is_finite() { preferred } else { MIN_FLOATING_PANE });
            Rect::from_center_size(bounds.center(), size)
        }
    }
}

/// Side margin that keeps a detail window's contents at most `max_content` wide, centered.
pub fn readable_margin(width: f32, pad: f32, max_content: f32) -> f32 {
    let pad = pad.max(0.0);
    if !(width.is_finite() && max_content.is_finite()) {
        return pad;
    }
    ((width - max_content) * 0.5).max(pad)
}

/// A button of the composer tool row (under the message input, inside the same box).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerTool {
    /// "Nhãn dán & Emoji": opens the sticker picker.
    Sticker,
    /// "Gửi hình ảnh": picks images to send.
    Image,
    /// "Đính kèm": attaches files or a folder.
    Attach,
    /// "Chụp màn hình": starts a screen capture.
    Screenshot,
    /// "Ghi âm": records a voice message.
    Voice,
    /// "Hẹn giờ": schedules a message.
    Schedule,
}

/// Left-to-right order of the composer tools: what to attach, how to express it, when to send.
/// The schedule button is drawn at the right end, next to Send.
pub const COMPOSER_TOOLS_DISPLAY_ORDER: [ComposerTool; 6] = [
    ComposerTool::Image,
    ComposerTool::Attach,
    ComposerTool::Screenshot,
    ComposerTool::Sticker,
    ComposerTool::Voice,
    ComposerTool::Schedule,
];

/// Order in which toolbar buttons keep their place when the row is short (first = kept longest).
pub const COMPOSER_TOOLS_PRIORITY: [ComposerTool; 6] = [
    ComposerTool::Sticker,
    ComposerTool::Image,
    ComposerTool::Attach,
    ComposerTool::Voice,
    ComposerTool::Screenshot,
    ComposerTool::Schedule,
];

/// Size of one composer toolbar button (and of the "…" overflow button).
pub const COMPOSER_TOOL_BUTTON_W: f32 = 30.0;
/// Horizontal gap between composer toolbar items.
pub const COMPOSER_TOOL_GAP: f32 = 2.0;
/// Width of the separator drawn between the attach tools and the sticker button.
pub const COMPOSER_TOOL_DIVIDER_W: f32 = 9.0;
/// Width of the Send button when it shows only its icon.
pub const COMPOSER_SEND_ICON_W: f32 = 40.0;

/// Buttons that fit on the composer toolbar row and the ones moved into the "…" menu.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolbarLayout {
    /// Buttons drawn on the row, in display order.
    pub visible: Vec<ComposerTool>,
    /// Buttons listed in the "…" menu, in display order. Empty when everything fits.
    pub overflowed: Vec<ComposerTool>,
    /// Whether the separator between the attach tools and the sticker button is drawn.
    pub show_divider: bool,
}

impl ToolbarLayout {
    /// Total width of the row, including the separator and the "…" button.
    pub fn width(&self) -> f32 {
        toolbar_row_width(self.visible.len(), self.show_divider, !self.overflowed.is_empty())
    }
}

fn toolbar_row_width(buttons: usize, divider: bool, overflow: bool) -> f32 {
    let items = buttons + usize::from(divider) + usize::from(overflow);
    let mut w = (buttons + usize::from(overflow)) as f32 * COMPOSER_TOOL_BUTTON_W;
    if divider {
        w += COMPOSER_TOOL_DIVIDER_W;
    }
    w + items.saturating_sub(1) as f32 * COMPOSER_TOOL_GAP
}

/// Fit the composer toolbar into one row `row_w` pixels wide.
///
/// Buttons are dropped from the end of [`COMPOSER_TOOLS_PRIORITY`] into a "…" menu until the
/// row fits. The sticker button always stays, even when nothing else fits.
pub fn toolbar_layout(row_w: f32) -> ToolbarLayout {
    let row_w = if row_w.is_finite() { row_w } else { 0.0 };
    let total = COMPOSER_TOOLS_PRIORITY.len();
    let build = |keep: usize| {
        let kept = &COMPOSER_TOOLS_PRIORITY[..keep];
        let visible: Vec<ComposerTool> = COMPOSER_TOOLS_DISPLAY_ORDER
            .iter()
            .copied()
            .filter(|t| kept.contains(t))
            .collect();
        let overflowed: Vec<ComposerTool> = COMPOSER_TOOLS_DISPLAY_ORDER
            .iter()
            .copied()
            .filter(|t| !kept.contains(t))
            .collect();
        let show_divider = visible.contains(&ComposerTool::Image);
        ToolbarLayout {
            visible,
            overflowed,
            show_divider,
        }
    };
    (1..=total)
        .rev()
        .map(build)
        .find(|layout| layout.width() <= row_w)
        .unwrap_or_else(|| build(1))
}

/// The composer tool row with the Send button locked at its right end.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposerBarLayout {
    /// Tools left of Send.
    pub tools: ToolbarLayout,
    /// Whether Send shows its text next to the icon.
    pub send_label: bool,
}

/// Fit the tools and the Send button into one row `row_w` pixels wide.
///
/// `labelled_send_w` is the width of Send with its text, `None` while there is nothing to send.
/// The text only shows when it costs no tool its place, so typing never moves a button into the
/// "…" menu.
pub fn composer_bar_layout(row_w: f32, labelled_send_w: Option<f32>) -> ComposerBarLayout {
    let tools = toolbar_layout(row_w - COMPOSER_SEND_ICON_W - COMPOSER_TOOL_GAP);
    let send_label = labelled_send_w.is_some_and(|w| tools.width() + COMPOSER_TOOL_GAP + w <= row_w);
    ComposerBarLayout { tools, send_label }
}

/// Height reserved below the message list for the composer and its banners.
///
/// Uses the height measured in the previous frame when there is one, otherwise `estimate`.
pub fn composer_reserved_height(measured: Option<f32>, estimate: f32) -> f32 {
    match measured {
        Some(h) if h.is_finite() && h > 0.0 => h,
        _ => estimate,
    }
}

/// Height of the message list once `reserved_bottom_h` is kept for the composer.
///
/// The list keeps at least 48 px so a nearly degenerate window still shows something.
pub fn chat_stream_height(avail_h: f32, reserved_bottom_h: f32) -> f32 {
    if !avail_h.is_finite() || avail_h <= 0.0 {
        return 64.0;
    }
    let reserved = if reserved_bottom_h.is_finite() {
        reserved_bottom_h.max(0.0)
    } else {
        0.0
    };
    (avail_h - reserved).max(48.0)
}

/// Visual line count of the composer text, capped at 5 like the input box.
///
/// `rows` is the row count of the text laid out with the input's real font and wrap width.
pub fn composer_visible_lines(rows: usize) -> usize {
    rows.clamp(1, 5)
}

/// A button of the chat header's action cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderAction {
    /// "Tìm trong hội thoại".
    Search,
    /// "Tin nhắn tự xoá".
    Vanish,
    /// "Gọi video" (or "Video Call" in groups).
    Video,
    /// "Gọi thoại": never moved into the menu.
    Audio,
    /// Info Drawer toggle: never moved into the menu.
    Drawer,
}

/// Order in which header buttons move into the "…" menu when the title needs room.
pub const HEADER_OVERFLOW_ORDER: [HeaderAction; 3] =
    [HeaderAction::Search, HeaderAction::Vanish, HeaderAction::Video];

/// Narrowest width the conversation title keeps before header buttons go into the menu.
pub const HEADER_TITLE_MIN_W: f32 = 140.0;

/// Header buttons that stay on the bar and the ones moved into the "…" menu.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderActionsFit {
    /// Buttons drawn on the bar, in the order given.
    pub visible: Vec<HeaderAction>,
    /// Buttons listed in the "…" menu, in the order given.
    pub overflowed: Vec<HeaderAction>,
    /// Width of the whole cluster, including `extra_w` and the "…" button.
    pub actions_w: f32,
}

/// Fit the header buttons beside the conversation title.
///
/// `actions` lists the buttons with their widths. `extra_w` covers fixed parts such as the
/// separator and padding. Buttons move into the menu in [`HEADER_OVERFLOW_ORDER`] until the
/// title keeps `title_min_w`; the call and drawer buttons always stay.
pub fn header_actions_fit(
    avail_w: f32,
    title_min_w: f32,
    actions: &[(HeaderAction, f32)],
    gap: f32,
    extra_w: f32,
    overflow_w: f32,
) -> HeaderActionsFit {
    let avail_w = if avail_w.is_finite() { avail_w } else { 0.0 };
    let measure = |dropped: &[HeaderAction]| {
        let kept: Vec<f32> = actions
            .iter()
            .filter(|(a, _)| !dropped.contains(a))
            .map(|(_, w)| *w)
            .collect();
        let has_menu = actions.iter().any(|(a, _)| dropped.contains(a));
        let items = kept.len() + usize::from(has_menu);
        kept.iter().sum::<f32>()
            + if has_menu { overflow_w } else { 0.0 }
            + items.saturating_sub(1) as f32 * gap
            + extra_w
    };
    let mut dropped: Vec<HeaderAction> = Vec::new();
    for next in HEADER_OVERFLOW_ORDER {
        if avail_w - measure(&dropped) >= title_min_w {
            break;
        }
        if actions.iter().any(|(a, _)| *a == next) {
            dropped.push(next);
        }
    }
    HeaderActionsFit {
        visible: actions
            .iter()
            .map(|(a, _)| *a)
            .filter(|a| !dropped.contains(a))
            .collect(),
        overflowed: actions
            .iter()
            .map(|(a, _)| *a)
            .filter(|a| dropped.contains(a))
            .collect(),
        actions_w: measure(&dropped),
    }
}

/// How the first line of the chat header is shared between the title and its status tag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeaderTitleFit {
    /// Widest the title may be drawn; it is cut with "…" past this.
    pub title_max_w: f32,
    /// Whether the tag ("Nhóm", "Bạn bè"…) is drawn after the title.
    pub show_tag: bool,
}

/// Share `row_w` between a title `title_w` wide and a tag `tag_w` wide, `gap` apart. The tag
/// takes only its measured width, and is left out when the title would keep less than
/// [`HEADER_TITLE_MIN_W`] (or less than its own width, when shorter).
pub fn header_title_fit(row_w: f32, title_w: f32, tag_w: f32, gap: f32) -> HeaderTitleFit {
    let row_w = if row_w.is_finite() { row_w.max(0.0) } else { 0.0 };
    let beside_tag = row_w - tag_w - gap;
    if beside_tag >= title_w.min(HEADER_TITLE_MIN_W) {
        HeaderTitleFit { title_max_w: beside_tag, show_tag: true }
    } else {
        HeaderTitleFit { title_max_w: row_w, show_tag: false }
    }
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

/// Width of a centred reading column inside `avail` pixels with `pad` on each side.
pub fn reading_column_width(avail: f32, pad: f32, max_w: f32) -> f32 {
    if !avail.is_finite() || avail <= 0.0 {
        return max_w.clamp(0.0, 320.0);
    }
    (avail - pad * 2.0).max(avail.min(240.0)).min(max_w)
}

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

/// Colours for [`responsive_tab_bar`].
#[derive(Debug, Clone, Copy)]
pub struct TabBarColors {
    pub active_fill: Color32,
    pub active_text: Color32,
    pub idle_fill: Color32,
    pub idle_text: Color32,
    pub hover_fill: Color32,
    pub border: Color32,
}

/// Draw a row of pill tabs that never overflow: labels fold into tooltips as space runs out.
///
/// `tabs` holds `(icon, label)` pairs; returns the index of the tab clicked this frame.
pub fn responsive_tab_bar(
    ui: &mut Ui,
    tabs: &[(&str, &str)],
    active: usize,
    height: f32,
    font_size: f32,
    colors: TabBarColors,
) -> Option<usize> {
    let font = FontId::proportional(font_size);
    let full_widths: Vec<f32> = tabs
        .iter()
        .map(|(icon, label)| {
            let w = ui.fonts_mut(|f| {
                f.layout_no_wrap(format!("{icon}  {label}"), font.clone(), Color32::WHITE)
                    .size()
                    .x
            });
            w + TAB_PAD_X * 2.0
        })
        .collect();
    let mode = tab_label_mode(ui.available_width(), &full_widths, active);
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = TAB_GAP;
        for (idx, (icon, label)) in tabs.iter().enumerate() {
            let is_active = idx == active;
            let show_label = match mode {
                TabLabelMode::Full => true,
                TabLabelMode::ActiveOnly => is_active,
                TabLabelMode::IconsOnly => false,
            };
            let w = if show_label {
                full_widths.get(idx).copied().unwrap_or(TAB_ICON_W)
            } else {
                TAB_ICON_W
            };
            let w = w.min(ui.available_width().max(TAB_ICON_W));
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
            let fill = if is_active {
                colors.active_fill
            } else if resp.hovered() {
                colors.hover_fill
            } else {
                colors.idle_fill
            };
            let rounding = CornerRadius::same(8);
            ui.painter().rect_filled(rect, rounding, fill);
            if !is_active {
                ui.painter()
                    .rect_stroke(rect, rounding, Stroke::new(1.0_f32, colors.border), egui::StrokeKind::Inside);
            }
            let text_col = if is_active {
                colors.active_text
            } else {
                colors.idle_text
            };
            let text = if show_label {
                format!("{icon}  {label}")
            } else {
                (*icon).to_string()
            };
            let painter = ui.painter().with_clip_rect(rect.shrink(2.0));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                font.clone(),
                text_col,
            );
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let resp = if show_label {
                resp
            } else {
                resp.on_hover_text_named(*label)
            };
            if resp.clicked() {
                clicked = Some(idx);
            }
        }
    });
    clicked
}

/// Height of an unread / reaction count pill.
pub const BADGE_PILL_HEIGHT: f32 = 18.0;
/// Narrowest count pill; a single digit renders as a circle of this diameter.
pub const BADGE_PILL_MIN_WIDTH: f32 = 18.0;
/// Horizontal padding on each side of the count inside a pill.
pub const BADGE_PILL_PAD_X: f32 = 5.0;

/// Width of a count pill whose label measures `label_w` points, so "99+" never clips.
pub fn badge_pill_width(label_w: f32) -> f32 {
    (label_w.max(0.0) + 2.0 * BADGE_PILL_PAD_X).max(BADGE_PILL_MIN_WIDTH)
}

/// Count label for a badge: the number itself, or `"{cap}+"` once it exceeds `cap`.
pub fn badge_count_label(count: usize, cap: usize) -> String {
    if count > cap {
        format!("{cap}+")
    } else {
        count.to_string()
    }
}

/// Smallest pointer target (WCAG 2.2 target size, level AA).
pub const MIN_HIT_TARGET: f32 = 24.0;

/// `rect` grown around its center to at least `MIN_HIT_TARGET` on each axis; the painted size
/// stays the same, only the clickable area widens. Rects already large enough are unchanged.
pub fn min_hit_rect(rect: egui::Rect) -> egui::Rect {
    let size = egui::Vec2::new(
        rect.width().max(MIN_HIT_TARGET),
        rect.height().max(MIN_HIT_TARGET),
    );
    if size == rect.size() {
        rect
    } else {
        egui::Rect::from_center_size(rect.center(), size)
    }
}

/// Body of a fixed-width panel on the right edge. Content wider than the panel is clipped
/// instead of reported: egui would otherwise move the panel's left edge by the overflow and let
/// the central area cover it.
pub fn fixed_panel_body<R>(ui: &mut eframe::egui::Ui, body: impl FnOnce(&mut eframe::egui::Ui) -> R) -> R {
    let rect = ui.max_rect();
    let mut content = ui.new_child(eframe::egui::UiBuilder::new().max_rect(rect));
    content.shrink_clip_rect(rect);
    body(&mut content)
}
