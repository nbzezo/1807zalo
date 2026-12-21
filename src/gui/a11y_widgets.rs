//! AccessKit metadata for custom-painted widgets (P9b, U12). Kept apart from `a11y.rs`, which
//! stays free of egui, so `tests/switch_a11y_regressions.rs` can check the tree headlessly.

use eframe::egui;

/// Announce a painted on/off switch as a checkbox named `label` whose toggled state is `on`.
pub fn describe_switch(resp: &egui::Response, label: &str, on: bool) {
    let enabled = resp.enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, label));
}
