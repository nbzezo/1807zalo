//! Width-driven layout rules shared by the secondary pages (Nhật ký, Danh bạ) and tab bars.
//!
//! The pages follow a master–detail pattern: on wide windows the list docks beside the
//! content, on medium windows it shrinks, and on narrow windows it collapses behind a
//! toggle and opens full-width in place of the content. Tab bars drop their labels to
//! icons (with tooltips) before they would ever overflow and get clipped.

use eframe::egui::{
    self, Color32, CursorIcon, FontId, Rounding, Sense, Stroke, Ui, Vec2,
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
            let w = ui.fonts(|f| {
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
            let rounding = Rounding::same(8.0);
            ui.painter().rect_filled(rect, rounding, fill);
            if !is_active {
                ui.painter()
                    .rect_stroke(rect, rounding, Stroke::new(1.0_f32, colors.border));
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
                resp.on_hover_text(*label)
            };
            if resp.clicked() {
                clicked = Some(idx);
            }
        }
    });
    clicked
}
