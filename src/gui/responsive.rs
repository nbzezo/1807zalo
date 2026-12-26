//! Width-driven layout rules shared by the secondary pages (Nhật ký, Danh bạ) and tab bars.
//!
//! The pages follow a master–detail pattern: on wide windows the list docks beside the
//! content, on medium windows it shrinks, and on narrow windows it collapses behind a
//! toggle and opens full-width in place of the content. Tab bars drop their labels to
//! icons (with tooltips) before they would ever overflow and get clipped.

use super::theme::ResponseA11yExt;
use crate::ui_core::control_metrics::MIN_HIT_TARGET;
use crate::ui_core::tab_bar::{tab_label_mode, TabLabelMode, TAB_GAP, TAB_ICON_W, TAB_PAD_X};
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Pos2, Rect, CornerRadius, Sense, Stroke, Ui, Vec2,
};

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
