//! The connection banner above the conversation (E3, U2).
//!
//! One compact line of fixed height: the text is elided instead of wrapping, so the banner never
//! pushes the header, the messages or the composer out of the panel. It also schedules the next
//! repaint at which it changes on its own, so it appears and turns into "interrupted" without
//! any input or worker event.

use super::*;

use crate::connection_state::{BannerView, RetryTicket, Tone, TEXT_RETRY};

/// Height of the banner, whatever the text or window size.
pub const BANNER_HEIGHT: f32 = 30.0;
const PAD_X: f32 = 10.0;
const BUTTON_PAD_X: f32 = 10.0;
const BUTTON_INSET_Y: f32 = 4.0;
const ICON_PX: f32 = 14.0;

/// Draw `view` (nothing when it has no banner) and schedule its next change. Returns the retry
/// ticket when "Thử lại" was clicked; the button is only offered when `retry_enabled`.
pub(super) fn show_with(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    view: &BannerView,
    retry_enabled: bool,
) -> Option<RetryTicket> {
    if let Some(after) = view.repaint_after {
        ui.ctx().request_repaint_after(after);
    }
    let banner = view.banner.as_ref()?;
    let (fill, stroke, fg, icon) = match banner.tone {
        Tone::Warning => (pal.warning_bg, pal.warning_border, pal.warning_fg, lucide::INFO),
        Tone::Danger => (pal.soft_tint(pal.danger), with_alpha(pal.danger, 90), pal.danger_text, lucide::BAN),
    };
    let width = ui.available_width().max(0.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, BANNER_HEIGHT), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(8), fill, Stroke::new(1.0_f32, stroke), egui::StrokeKind::Inside);
    let inner = rect.shrink2(Vec2::new(PAD_X, 0.0));
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    row.set_clip_rect(inner.intersect(ui.clip_rect()));
    let retry = view.retry.as_ref().filter(|_| retry_enabled && banner.retry);
    let clicked = retry.is_some() && retry_button(&mut row, pal, fg).clicked();
    row.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.label(RichText::new(icon).font(icon_font(ICON_PX)).color(fg));
        ui.add(egui::Label::new(RichText::new(banner.text).role(TextRole::Label).color(fg)).truncate());
    });
    if banner.tone == Tone::Danger {
        announce_live(ui.ctx(), ui.scope_id().with(("connection_banner", banner.text)), banner.text, true);
    }
    clicked.then(|| retry.cloned()).flatten()
}

/// Compact secondary button in the banner's label size.
fn retry_button(ui: &mut egui::Ui, pal: &ThemePalette, fg: Color32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(TEXT_RETRY.to_owned(), role_font(TextRole::Label), fg);
    let size = Vec2::new(galley.size().x + 2.0 * BUTTON_PAD_X, BANNER_HEIGHT - 2.0 * BUTTON_INSET_Y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), TEXT_RETRY));
    if ui.is_rect_visible(rect) {
        let rounding = CornerRadius::same(6);
        let fill = if response.hovered() { pal.bg_hover } else { pal.bg_elevated };
        ui.painter().rect(rect, rounding, fill, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, fg);
    }
    response
}

/// [`show_with`] in the default light or dark palette (no user colour overrides).
pub fn show(ui: &mut egui::Ui, dark: bool, view: &BannerView, retry_enabled: bool) -> Option<RetryTicket> {
    let pal = if dark { ThemePalette::dark() } else { ThemePalette::light() };
    show_with(ui, &pal, view, retry_enabled)
}
