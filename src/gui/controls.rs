//! Shared controls for the Tasks and Notes pages (and any page that adopts them): primary,
//! secondary and icon buttons, segmented controls, filter chips, property rows and the
//! date-time field with its calendar popup. Colors come from `ThemePalette`, text sizes from
//! `TextRole`, corner radii from the ladder in `docs/DESIGN.md`.

use super::*;
use super::date_pick;

/// Height of action buttons and icon buttons.
const CONTROL_HEIGHT: f32 = 30.0;
const BUTTON_PAD_X: f32 = 12.0;
/// Segments, chips and day cells.
const COMPACT_HEIGHT: f32 = 26.0;
const SEGMENT_PAD_X: f32 = 10.0;
const SEGMENT_TRACK_PAD: f32 = 2.0;
const CHIP_PAD_X: f32 = 10.0;
const CHIP_DOT: f32 = 8.0;
const DAY_CELL: f32 = 36.0;
const ICON_SIZE: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Danger,
}

/// The one main action of a page or panel (Tạo, Lưu): accent fill, white semibold text.
pub(super) fn primary_button(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, enabled: bool) -> egui::Response {
    action_button(ui, pal, text, enabled, ButtonKind::Primary, None)
}

/// Primary button with its keyboard shortcut drawn faintly after the text ("Lưu  Ctrl+S").
pub(super) fn primary_button_hint(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, hint: &str, enabled: bool) -> egui::Response {
    action_button(ui, pal, text, enabled, ButtonKind::Primary, Some(hint))
}

/// Any other text action (Hủy, Tải lại…): elevated surface with a 1px border.
pub(super) fn secondary_button(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, enabled: bool) -> egui::Response {
    action_button(ui, pal, text, enabled, ButtonKind::Secondary, None)
}

/// Destructive confirmation (Xóa vĩnh viễn, Bỏ thay đổi): danger fill, white semibold text.
pub(super) fn danger_button(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, enabled: bool) -> egui::Response {
    action_button(ui, pal, text, enabled, ButtonKind::Danger, None)
}

fn action_button(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, enabled: bool, kind: ButtonKind, hint: Option<&str>) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (weight, color) = match kind {
            ButtonKind::Primary | ButtonKind::Danger => (Weight::SemiBold, pal.primary_fg),
            ButtonKind::Secondary if enabled => (Weight::Regular, pal.text_primary),
            ButtonKind::Secondary => (Weight::Regular, pal.text_muted),
        };
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), role_font_weighted(TextRole::Body, weight), color);
        let hint = hint.map(|hint| ui.painter().layout_no_wrap(hint.to_owned(), role_font(TextRole::Caption), with_alpha(color, 170)));
        let hint_width = hint.as_ref().map_or(0.0, |hint| hint.size().x + 8.0);
        let size = Vec2::new(galley.size().x + hint_width + 2.0 * BUTTON_PAD_X, CONTROL_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
        let hovered = enabled && response.hovered();
        if ui.is_rect_visible(rect) {
            let rounding = CornerRadius::same(8);
            let painter = ui.painter();
            match kind {
                ButtonKind::Primary => {
                    let fill = if enabled { pal.primary } else { pal.primary.gamma_multiply(0.45) };
                    painter.rect_filled(rect, rounding, fill);
                    if hovered {
                        painter.rect_filled(rect, rounding, hover_overlay(pal));
                    }
                }
                ButtonKind::Danger => {
                    let fill = if enabled { pal.danger } else { pal.danger.gamma_multiply(0.45) };
                    painter.rect_filled(rect, rounding, fill);
                    if hovered {
                        painter.rect_filled(rect, rounding, hover_overlay(pal));
                    }
                }
                ButtonKind::Secondary => {
                    let fill = if hovered { pal.bg_hover } else { pal.bg_elevated };
                    painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
                }
            }
            let text_pos = Pos2::new(rect.left() + BUTTON_PAD_X, rect.center().y - galley.size().y * 0.5);
            if let Some(hint) = hint {
                let hint_pos = Pos2::new(text_pos.x + galley.size().x + 8.0, rect.center().y - hint.size().y * 0.5);
                painter.galley(hint_pos, hint, color);
            }
            painter.galley(text_pos, galley, color);
        }
        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    })
    .inner
}

/// Darkens (light mode) or lightens (dark mode) a filled control under the pointer without a
/// second accent color, so white text on it keeps its contrast.
fn hover_overlay(pal: &ThemePalette) -> Color32 {
    if pal.is_dark {
        Color32::from_white_alpha(22)
    } else {
        Color32::from_black_alpha(26)
    }
}

/// 30px icon-only button; `tooltip` is also its screen-reader name.
pub(super) fn icon_button(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    icon: &str,
    tooltip: &str,
    enabled: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(CONTROL_HEIGHT), Sense::click());
        if ui.is_rect_visible(rect) {
            if enabled && response.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(6), pal.bg_hover);
            }
            let color = if enabled { pal.text_secondary } else { pal.text_muted };
            draw_lucide_icon(ui.painter(), rect.center(), icon, ICON_SIZE, color);
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text_named(tooltip)
    })
    .inner
}

/// Widest a [`segmented`] track with `labels` gets, for callers that budget a header row.
pub(super) fn segmented_width(ui: &egui::Ui, labels: &[String]) -> f32 {
    let font = role_font_weighted(TextRole::Label, Weight::SemiBold);
    let text: f32 = labels
        .iter()
        .map(|label| ui.painter().layout_no_wrap(label.clone(), font.clone(), Color32::WHITE).size().x)
        .sum();
    text + labels.len() as f32 * (2.0 * SEGMENT_PAD_X + SEGMENT_TRACK_PAD) + SEGMENT_TRACK_PAD
}

/// Mutually exclusive choices on one track (Danh sách | Lịch, Ngày | Tuần | Tháng). Returns
/// true when the user picked a different option this frame.
pub(super) fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let font = |selected: bool| {
        role_font_weighted(TextRole::Label, if selected { Weight::SemiBold } else { Weight::Regular })
    };
    let widths: Vec<f32> = options
        .iter()
        .map(|(option, label)| {
            let galley = ui
                .painter()
                .layout_no_wrap((*label).to_owned(), font(*option == *value), pal.text_primary);
            galley.size().x + 2.0 * SEGMENT_PAD_X
        })
        .collect();
    let gap = SEGMENT_TRACK_PAD;
    let total = widths.iter().sum::<f32>()
        + gap * options.len().saturating_sub(1) as f32
        + 2.0 * SEGMENT_TRACK_PAD;
    let (track, track_response) = ui.allocate_exact_size(
        Vec2::new(total, COMPACT_HEIGHT + 2.0 * SEGMENT_TRACK_PAD),
        Sense::hover(),
    );
    ui.painter().rect_filled(track, CornerRadius::same(8), pal.bg_input_track);
    let mut changed = false;
    let mut x = track.left() + SEGMENT_TRACK_PAD;
    for (index, ((option, label), width)) in options.iter().zip(&widths).enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(x, track.top() + SEGMENT_TRACK_PAD),
            Vec2::new(*width, COMPACT_HEIGHT),
        );
        x += width + gap;
        let selected = *option == *value;
        let response = ui
            .interact(rect, track_response.id.with(index), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, *label)
        });
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
        let painter = ui.painter();
        if selected {
            let fill = if pal.is_dark { pal.bg_hover } else { pal.bg_elevated };
            painter.rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        } else if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(6), pal.text_primary.gamma_multiply(0.06));
        }
        let color = if selected { pal.text_primary } else { pal.text_secondary };
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, *label, font(selected), color);
    }
    changed
}

/// Toggleable pill for quick views and filters, optionally led by a label-color dot.
pub(super) fn filter_chip(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    selected: bool,
    label: &str,
    dot: Option<Color32>,
) -> egui::Response {
    chip(ui, pal, selected, label, dot, None)
}

fn day_cell(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    day: chrono::NaiveDate,
    month: chrono::NaiveDate,
    selected: bool,
    today: bool,
) -> egui::Response {
    use chrono::Datelike;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(DAY_CELL, COMPACT_HEIGHT + 2.0), Sense::click());
    let label = day.day().to_string();
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            selected,
            day.format("%d/%m/%Y").to_string(),
        )
    });
    if ui.is_rect_visible(rect) {
        let circle = Rect::from_center_size(rect.center(), Vec2::splat(COMPACT_HEIGHT));
        let painter = ui.painter();
        let in_month = day.month() == month.month() && day.year() == month.year();
        let color = if selected {
            painter.rect_filled(circle, CornerRadius::from(COMPACT_HEIGHT * 0.5), pal.primary);
            pal.primary_fg
        } else {
            if response.hovered() {
                painter.rect_filled(circle, CornerRadius::from(COMPACT_HEIGHT * 0.5), pal.bg_hover);
            }
            if today {
                painter.rect_stroke(circle, CornerRadius::from(COMPACT_HEIGHT * 0.5), Stroke::new(1.0_f32, pal.primary_text), egui::StrokeKind::Inside);
            }
            match (today, in_month) {
                (true, _) => pal.primary_text,
                (false, true) => pal.text_primary,
                (false, false) => pal.text_muted,
            }
        };
        let weight = if selected || today { Weight::SemiBold } else { Weight::Regular };
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, role_font_weighted(TextRole::Label, weight), color);
    }
    response
}

/// Width of the right-hand detail panes (task details, note editor).
const DRAWER_WIDTH: f32 = 460.0;
const DRAWER_MARGIN: f32 = 12.0;
const ROUND_CHECK: f32 = 18.0;

/// Search box: the standard input frame with a leading search icon.
pub(super) fn search_field(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    text: &mut String,
    hint: &str,
    name: &str,
    width: f32,
) -> egui::Response {
    let id = ui.make_persistent_id(("search_field", name));
    let focused = ui.memory(|memory| memory.has_focus(id));
    styled_input_frame(pal, focused)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(80.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(lucide::SEARCH).font(icon_font(14.0)).color(pal.text_muted));
                ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(PLAIN_TEXT_FRAME)
                        .hint_text(hint)
                        .desired_width(ui.available_width()),
                )
                .named(name)
            })
            .inner
        })
        .inner
}

/// Filter chip that opens a dropdown below it; `active` counts the chosen values and is shown
/// in the chip ("Trạng thái · 2"). Returns the dropdown's result while it is open.
pub(super) fn chip_menu<R>(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    label: &str,
    active: usize,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let popup_id = ui.make_persistent_id(("chip_menu", label));
    let text = if active > 0 { format!("{label} · {active}") } else { label.to_owned() };
    let response = chip(ui, pal, active > 0, &text, None, Some(lucide::CHEVRON_DOWN));
    if response.clicked() {
        egui::Popup::toggle_id(ui.ctx(), popup_id);
    }
    popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(200.0);
            add_contents(ui)
        },
    )
}

/// Chip body shared by `filter_chip` and `chip_menu`.
fn chip(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    selected: bool,
    label: &str,
    dot: Option<Color32>,
    trailing: Option<&str>,
) -> egui::Response {
    let font = role_font_weighted(TextRole::Label, if selected { Weight::SemiBold } else { Weight::Regular });
    let color = if selected { pal.primary_text } else { pal.text_secondary };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, color);
    let lead = if dot.is_some() { CHIP_DOT + 6.0 } else { 0.0 };
    let tail = if trailing.is_some() { 16.0 } else { 0.0 };
    let size = Vec2::new(galley.size().x + lead + tail + 2.0 * CHIP_PAD_X, COMPACT_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label)
    });
    if ui.is_rect_visible(rect) {
        let rounding = CornerRadius::same(11);
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, rounding, pal.bg_selected);
        } else {
            let fill = if response.hovered() { pal.bg_hover } else { Color32::TRANSPARENT };
            painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        }
        let mut x = rect.left() + CHIP_PAD_X;
        if let Some(dot) = dot {
            painter.circle_filled(Pos2::new(x + CHIP_DOT * 0.5, rect.center().y), CHIP_DOT * 0.5, dot);
            x += lead;
        }
        let text_width = galley.size().x;
        painter.galley(Pos2::new(x, rect.center().y - galley.size().y * 0.5), galley, color);
        if let Some(icon) = trailing {
            let center = Pos2::new(x + text_width + 4.0 + 6.0, rect.center().y);
            painter.text(center, egui::Align2::CENTER_CENTER, icon, icon_font(12.0), color);
        }
    }
    response
}

/// Round completion toggle for task rows; 18px painted, 24px clickable.
pub(super) fn round_check(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    checked: &mut bool,
    enabled: bool,
    name: &str,
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ROUND_CHECK), sense);
    let mut response = if enabled { response.widen_hit(ui) } else { response };
    if enabled && response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    let value = *checked;
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, value, name));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = ROUND_CHECK * 0.5;
        if value {
            let fill = if enabled { pal.primary } else { pal.text_muted };
            painter.circle_filled(rect.center(), radius, fill);
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, lucide::CHECK, icon_font(12.0), pal.primary_fg);
        } else {
            let stroke = match (enabled, response.hovered()) {
                (true, true) => pal.primary_text,
                (true, false) => pal.text_secondary,
                (false, _) => pal.border,
            };
            painter.circle_stroke(rect.center(), radius - 0.75, Stroke::new(1.5_f32, stroke));
        }
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Icon plus caption, for row and card metadata ("Hạn 18/12 17:00", "2/5").
pub(super) fn meta(ui: &mut egui::Ui, icon: &str, text: &str, color: Color32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(RichText::new(icon).font(icon_font(12.0)).color(color));
        ui.label(RichText::new(text).role(TextRole::Caption).color(color));
    })
    .response
}

/// Group heading inside a list ("Quá hạn 3"); `color` overrides the muted default.
pub(super) fn section_header(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, count: Option<usize>, color: Option<Color32>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(text)
                .font(role_font_weighted(TextRole::Label, Weight::SemiBold))
                .color(color.unwrap_or(pal.text_secondary)),
        );
        if let Some(count) = count {
            ui.label(RichText::new(count.to_string()).role(TextRole::Caption).color(pal.text_muted));
        }
    });
}

/// Tone of an inline notice.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Danger,
    Warning,
    Info,
}

/// Inline banner for errors, pending work and resumable drafts, with an optional action.
/// Returns true when the action was clicked.
pub(super) fn notice(ui: &mut egui::Ui, pal: &ThemePalette, tone: Tone, text: &str, action: Option<&str>) -> bool {
    let (fill, stroke, fg, icon) = match tone {
        Tone::Danger => (with_alpha(pal.danger, 20), with_alpha(pal.danger, 90), pal.danger_text, lucide::BAN),
        Tone::Warning => (pal.warning_bg, pal.warning_border, pal.warning_fg, lucide::INFO),
        Tone::Info => (pal.bg_elevated, pal.border, pal.text_primary, lucide::INFO),
    };
    let mut clicked = false;
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 6))
        .stroke_inside()
        .show(ui, |ui| {
            let row = Vec2::new(ui.available_width(), CONTROL_HEIGHT);
            ui.set_width(row.x);
            ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(action) = action {
                    clicked = secondary_button(ui, pal, action, ui.is_enabled()).clicked();
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                    ui.label(RichText::new(icon).font(icon_font(14.0)).color(fg));
                    ui.label(RichText::new(text).role(TextRole::Body).color(fg));
                });
            });
        });
    if tone == Tone::Danger {
        announce_live(ui.ctx(), ui.scope_id().with(("notice", text)), text, true);
    }
    clicked
}

/// Centered empty-state block: icon, title, hint.
pub(super) fn empty_state(ui: &mut egui::Ui, pal: &ThemePalette, icon: &str, title: &str, hint: &str) {
    ui.add_space(32.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icon).font(icon_font(28.0)).color(pal.text_muted));
        ui.label(RichText::new(title).font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
        ui.label(RichText::new(hint).role(TextRole::Body).color(pal.text_secondary));
    });
}

/// Previous/next pager ("1–50 / 120"); returns -1, 0 or 1.
pub(super) fn pager(ui: &mut egui::Ui, pal: &ThemePalette, start: usize, end: usize, total: usize) -> i32 {
    let mut step = 0;
    ui.horizontal(|ui| {
        if icon_button(ui, pal, lucide::CHEVRON_LEFT, "Trang trước", start > 0).clicked() {
            step = -1;
        }
        let first = if total == 0 { 0 } else { start + 1 };
        ui.label(RichText::new(format!("{first}–{end} / {total}")).role(TextRole::Label).color(pal.text_secondary));
        if icon_button(ui, pal, lucide::CHEVRON_RIGHT, "Trang sau", end < total).clicked() {
            step = 1;
        }
    });
    step
}

/// Background shape for a card or row painted after its contents were laid out: fill, 1px
/// border, rounding 10 (rows) or 12 (cards).
pub(super) fn card_shape(rect: Rect, rounding: f32, fill: Color32, stroke: Color32) -> egui::Shape {
    egui::Shape::Rect(egui::epaint::RectShape::new(
        rect,
        CornerRadius::from(rounding),
        fill,
        Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    ))
}

/// Selected chip with a trailing ✕ icon; clicking it removes the filter it stands for.
pub(super) fn removable_chip(ui: &mut egui::Ui, pal: &ThemePalette, label: &str, dot: Option<Color32>) -> egui::Response {
    chip(ui, pal, true, label, dot, Some(lucide::X))
}

/// Icon button that stays highlighted while its state is on (Ghim, Lưu trữ).
pub(super) fn icon_toggle(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    icon: &str,
    tooltip: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(CONTROL_HEIGHT), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, active, tooltip));
        if ui.is_rect_visible(rect) {
            if active {
                ui.painter().rect_filled(rect, CornerRadius::same(6), pal.bg_selected);
            } else if enabled && response.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(6), pal.bg_hover);
            }
            let color = match (enabled, active) {
                (false, _) => pal.text_muted,
                (true, true) => pal.primary_text,
                (true, false) => pal.text_secondary,
            };
            draw_lucide_icon(ui.painter(), rect.center(), icon, ICON_SIZE, color);
        }
        response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tooltip)
    })
    .inner
}

/// Result of a control that owns a popover this frame.
pub(super) struct Popover {
    /// The popover was open at the start or the end of this frame; editors treat it like an
    /// open menu so Escape closes it before the editor.
    pub(super) open: bool,
}

fn popover_below(
    ui: &mut egui::Ui,
    popup_id: Id,
    anchor: &egui::Response,
    min_width: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Popover {
    let was_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    if anchor.clicked() {
        egui::Popup::toggle_id(ui.ctx(), popup_id);
    }
    popup_below_widget(
        ui,
        popup_id,
        anchor,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(min_width);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            add_contents(ui)
        },
    );
    Popover { open: was_open || egui::Popup::is_id_open(ui.ctx(), popup_id) }
}

/// Icon button that opens a popover below it (Nhắc, Nhãn, Màu, ⋮ in the note toolbar).
pub(super) fn icon_popover(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    icon: &str,
    tooltip: &str,
    active: bool,
    enabled: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Popover {
    let popup_id = ui.make_persistent_id(("icon_popover", tooltip));
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let anchor = icon_toggle(ui, pal, icon, tooltip, active || open, enabled);
    popover_below(ui, popup_id, &anchor, 220.0, add_contents)
}

/// Read-only pill with a leading icon, or a label color `dot` (quick-add preview chips).
pub(super) fn badge(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    icon: &str,
    text: &str,
    set: bool,
    dot: Option<Color32>,
) -> egui::Response {
    let font = role_font(TextRole::Label);
    let color = if set { pal.text_primary } else { pal.text_secondary };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let lead = if dot.is_some() { CHIP_DOT + 6.0 } else { ICON_SIZE };
    let size = Vec2::new(galley.size().x + lead + 6.0 + 2.0 * CHIP_PAD_X, COMPACT_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let rounding = CornerRadius::same(11);
        let painter = ui.painter();
        let fill = match (set, response.hovered()) {
            (_, true) => pal.bg_hover,
            (true, false) => pal.bg_input_track,
            (false, false) => Color32::TRANSPARENT,
        };
        let stroke = if set { Stroke::NONE } else { Stroke::new(1.0_f32, pal.border) };
        painter.rect(rect, rounding, fill, stroke, egui::StrokeKind::Inside);
        let x = rect.left() + CHIP_PAD_X;
        match dot {
            Some(dot) => {
                painter.circle_filled(Pos2::new(x + CHIP_DOT * 0.5, rect.center().y), CHIP_DOT * 0.5, dot);
            }
            None => {
                painter.text(Pos2::new(x + 6.0, rect.center().y), egui::Align2::CENTER_CENTER, icon, icon_font(13.0), pal.text_secondary);
            }
        }
        painter.galley(Pos2::new(x + lead + 6.0, rect.center().y - galley.size().y * 0.5), galley, color);
    }
    response
}

/// What leads a left-column row: a Lucide icon or a color dot (task lists, labels).
#[derive(Clone, Copy)]
pub(super) enum NavMark<'a> {
    Icon(&'a str),
    /// A page's emoji icon, drawn with the text font (which falls back to Noto Emoji).
    Emoji(&'a str),
    Dot(Color32),
}

/// One row of a page's left column.
pub(super) struct NavItem<'a> {
    pub(super) mark: NavMark<'a>,
    pub(super) text: &'a str,
    pub(super) count: Option<usize>,
    /// Draw a non-zero count in the danger color (Quá hạn).
    pub(super) alert: bool,
}

/// Row of a page's left column ("Hôm nay 3"): mark, name, count at the right; the selected row
/// gets the selection fill.
pub(super) fn nav_item(ui: &mut egui::Ui, pal: &ThemePalette, item: &NavItem, selected: bool) -> egui::Response {
    let NavItem { mark, text, count, alert } = *item;
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, CONTROL_HEIGHT + 2.0), Sense::click());
    let name = match count {
        Some(count) => format!("{text}, {count}"),
        None => text.to_owned(),
    };
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, &name));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = match (selected, response.hovered()) {
            (true, _) => Some(pal.bg_selected),
            (false, true) => Some(pal.bg_hover),
            (false, false) => None,
        };
        if let Some(fill) = fill {
            painter.rect_filled(rect, CornerRadius::same(6), fill);
        }
        let mut x = rect.left() + 8.0;
        match mark {
            NavMark::Dot(color) => {
                painter.circle_filled(Pos2::new(x + 7.0, rect.center().y), 5.0, color);
            }
            NavMark::Icon(icon) => draw_lucide_icon(painter, Pos2::new(x + 8.0, rect.center().y), icon, 15.0, if selected { pal.text_primary } else { pal.text_secondary }),
            NavMark::Emoji(icon) => {
                painter.text(Pos2::new(x + 8.0, rect.center().y), egui::Align2::CENTER_CENTER, icon, role_font_weighted(TextRole::Body, Weight::Regular), pal.text_primary);
            }
        }
        x += 24.0;
        let right = if count.is_some() { 36.0 } else { 8.0 };
        let font = if selected { role_font_weighted(TextRole::Body, Weight::SemiBold) } else { role_font(TextRole::Body) };
        let galley = one_line(ui, text, font, pal.text_primary, (rect.right() - right - x).max(20.0));
        painter.galley(Pos2::new(x, rect.center().y - galley.size().y * 0.5), galley, pal.text_primary);
        if let Some(count) = count {
            let color = if alert && count > 0 { pal.danger_text } else { pal.text_muted };
            let font = if alert && count > 0 { role_font_weighted(TextRole::Caption, Weight::SemiBold) } else { role_font(TextRole::Caption) };
            painter.text(Pos2::new(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, count.to_string(), font, color);
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Frameless accent action inside a pane ("+ Thêm mục", "Gỡ nguồn").
pub(super) fn text_button(ui: &mut egui::Ui, pal: &ThemePalette, icon: Option<&str>, text: &str, enabled: bool) -> egui::Response {
    let label = match icon {
        Some(icon) => RichText::new(format!("{icon} {text}")),
        None => RichText::new(text),
    };
    let color = if enabled { pal.primary_text } else { pal.text_muted };
    ui.add_enabled(enabled, egui::Button::new(label.role(TextRole::Label).color(color)).frame(false))
        .on_hover_cursor(CursorIcon::PointingHand)
}

const PROGRESS_HEIGHT: f32 = 4.0;

/// Thin progress track for checklists.
pub(super) fn progress_bar(ui: &mut egui::Ui, pal: &ThemePalette, done: usize, total: usize) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, PROGRESS_HEIGHT), Sense::hover());
    let rounding = CornerRadius::from(PROGRESS_HEIGHT * 0.5);
    ui.painter().rect_filled(rect, rounding, pal.bg_input_track);
    if total > 0 && done > 0 {
        let fraction = (done.min(total) as f32) / (total as f32);
        let filled = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        ui.painter().rect_filled(filled, rounding, pal.primary);
    }
}

/// Screen width from which a pinned detail window may dock as a right-hand column.
const DOCK_MIN_SCREEN: f32 = 1100.0;
/// Below this width the detail window becomes a sheet over a scrim.
const SHEET_BELOW: f32 = 800.0;
const PANE_PAD: f32 = 16.0;
const PANE_TITLE_HEIGHT: f32 = 40.0;
const PANE_ROUNDING: f32 = 12.0;

/// How a detail pane was shown this frame.
pub(super) struct Pane {
    /// The pane asked to close: its ✕ button, the minimized bar's ✕, or the sheet's scrim.
    pub(super) closed: bool,
    /// The pane's contents were drawn (false while minimized). Keys such as Esc apply only then.
    pub(super) shown: bool,
    /// The extra title-bar action of `PaneSpec::action` was clicked.
    pub(super) action: bool,
}

/// What a detail pane shows in its title bar and how wide its floating window starts.
pub(super) struct PaneSpec<'a> {
    /// Separates the remembered window state of task and note details.
    pub(super) kind: &'static str,
    pub(super) icon: &'a str,
    pub(super) title: &'a str,
    pub(super) width: f32,
    /// Widest the contents may read: caps the floating window and centers them when maximized.
    pub(super) max_content: f32,
    /// Note color washed over `bg_elevated`.
    pub(super) tint: Option<Color32>,
    /// Open as the right-hand column until the user unpins it (task details, Lark-style).
    pub(super) default_pinned: bool,
    /// Extra title-bar action before Ghim ("Toàn trang"): icon and name.
    pub(super) action: Option<(&'a str, &'a str)>,
}

/// Pinned / minimized / maximized choice of one kind of detail window, kept for the session.
#[derive(Clone, Copy, Default)]
struct PaneState {
    pinned: bool,
    minimized: bool,
    maximized: bool,
    /// Last rect of the floating (not maximized) window, restored after "Thu về cỡ cũ".
    normal: Option<Rect>,
    /// Bumped when the window leaves the maximized state, so egui forgets its stored rect and
    /// opens the floating window at `normal`.
    generation: u32,
}

fn pane_state_id(kind: &str) -> Id {
    Id::unique(("detail_pane_state", kind))
}

/// Whether the detail pane covers its list (narrow sheet), so the list must not take input.
pub(super) fn pane_modal(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < SHEET_BELOW
}

/// Whether the detail window of `kind` shows as the right-hand column (pinned on a window wide
/// enough to dock).
pub(super) fn pane_docked(ctx: &egui::Context, kind: &str, default_pinned: bool) -> bool {
    ctx.content_rect().width() >= DOCK_MIN_SCREEN
        && ctx.data(|data| data.get_temp::<PaneState>(pane_state_id(kind))).map_or(default_pinned, |state| state.pinned)
}

/// "Mở rộng" of a pinned column: unpin it and open the window maximized.
pub(super) fn pane_expand(ctx: &egui::Context, kind: &str) {
    let id = pane_state_id(kind);
    ctx.data_mut(|data| {
        let mut state: PaneState = data.get_temp(id).unwrap_or_default();
        state.pinned = false;
        state.minimized = false;
        state.maximized = true;
        data.insert_temp(id, state);
    });
}

/// Leave the maximized state: the window floats again at its last size.
pub(super) fn pane_float(ctx: &egui::Context, kind: &str) {
    let id = pane_state_id(kind);
    ctx.data_mut(|data| {
        let mut state: PaneState = data.get_temp(id).unwrap_or_default();
        state.maximized = false;
        state.pinned = false;
        data.insert_temp(id, state);
    });
}

/// Whether the detail window of `kind` is maximized (and neither minimized nor pinned).
pub(super) fn pane_maximized(ctx: &egui::Context, kind: &str) -> bool {
    ctx.data(|data| data.get_temp::<PaneState>(pane_state_id(kind))).is_some_and(|state| state.maximized && !state.minimized && !state.pinned)
}

/// Bring a minimized detail window back, e.g. when another item is opened.
pub(super) fn pane_restore(ctx: &egui::Context, kind: &str) {
    let id = pane_state_id(kind);
    ctx.data_mut(|data| {
        let mut state: PaneState = data.get_temp(id).unwrap_or_default();
        state.minimized = false;
        data.insert_temp(id, state);
    });
}

fn paint_pane_tint(ui: &egui::Ui, tint: Option<Color32>, rounding: f32) {
    if let Some(tint) = tint {
        let rect = ui.max_rect();
        ui.painter().with_clip_rect(rect).rect_filled(rect, CornerRadius::from(rounding), tint);
    }
}

/// Title bar of a detail window: icon, title, then Ghim · Thu nhỏ · Phóng to · Đóng. `window`
/// false leaves only Đóng (narrow sheet). Returns true when Đóng was clicked.
fn pane_title_bar(ui: &mut egui::Ui, pal: &ThemePalette, spec: &PaneSpec, state: &mut PaneState, window: bool, dock_ok: bool) -> (bool, bool) {
    let mut close = false;
    let mut action = false;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(Vec2::new(width, PANE_TITLE_HEIGHT), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(Vec2::new(width, PANE_TITLE_HEIGHT));
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(10.0);
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(ICON_SIZE + 4.0), Sense::hover());
        draw_lucide_icon(ui.painter(), icon_rect.center(), spec.icon, ICON_SIZE, pal.text_secondary);
        ui.add_space(6.0);
        let extra = if spec.action.is_some() { 1.0 } else { 0.0 };
        let buttons = (if window { 4.0 } else { 1.0 } + extra) * (CONTROL_HEIGHT + 2.0) + 12.0;
        let galley = one_line(ui, spec.title, role_font_weighted(TextRole::Label, Weight::SemiBold), pal.text_primary, ui.available_width() - buttons);
        ui.label(galley);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(6.0);
            if icon_button(ui, pal, lucide::X, "Đóng (Esc)", true).clicked() {
                close = true;
            }
            if !window {
                if let Some((icon, name)) = spec.action {
                    action |= icon_button(ui, pal, icon, name, true).clicked();
                }
                return;
            }
            let (icon, name) = if state.maximized { (lucide::MINIMIZE_2, "Thu về cỡ cũ") } else { (lucide::MAXIMIZE_2, "Phóng to") };
            if icon_button(ui, pal, icon, name, !state.pinned).clicked() {
                state.maximized = !state.maximized;
            }
            if icon_button(ui, pal, lucide::MINUS, "Thu nhỏ", true).clicked() {
                state.minimized = true;
            }
            let (name, hint) = if state.pinned {
                ("Bỏ ghim, trả về cửa sổ nổi", "Bỏ ghim, trả về cửa sổ nổi")
            } else if dock_ok {
                ("Ghim thành cột bên phải", "Ghim thành cột bên phải")
            } else {
                ("Ghim thành cột bên phải", "Cửa sổ hẹp, chưa ghim được")
            };
            let pin = icon_toggle(ui, pal, lucide::PIN, name, state.pinned, state.pinned || dock_ok);
            if pin.clicked() {
                state.pinned = !state.pinned;
                state.maximized = false;
            }
            if !dock_ok && !state.pinned {
                pin.on_disabled_hover_text(hint);
            }
            if let Some((icon, name)) = spec.action {
                action |= icon_button(ui, pal, icon, name, true).clicked();
            }
        });
    });
    (close, action)
}

/// Popup as wide as `anchor`, under it, while `popup_id` is the open popup.
pub(super) fn popup_below_widget<R>(
    ui: &egui::Ui,
    popup_id: Id,
    anchor: &egui::Response,
    close: egui::PopupCloseBehavior,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    anchored_popup(ui, popup_id, anchor, egui::RectAlign::BOTTOM_START, close, add_contents)
}

/// Like [`popup_below_widget`], but above `anchor`.
pub(super) fn popup_above_widget<R>(
    ui: &egui::Ui,
    popup_id: Id,
    anchor: &egui::Response,
    close: egui::PopupCloseBehavior,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    anchored_popup(ui, popup_id, anchor, egui::RectAlign::TOP_START, close, add_contents)
}

fn anchored_popup<R>(
    ui: &egui::Ui,
    popup_id: Id,
    anchor: &egui::Response,
    align: egui::RectAlign,
    close: egui::PopupCloseBehavior,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let frame = egui::Frame::popup(ui.style()).stroke_inside();
    let inner_width = (anchor.rect.width() - frame.total_margin().sum().x).max(0.0);
    egui::Popup::new(popup_id, ui.ctx().clone(), anchor, ui.layer_id())
        .open_memory(None)
        .align(align)
        .align_alternatives(&[])
        .close_behavior(close)
        .width(inner_width)
        .layout(egui::Layout::top_down_justified(egui::Align::LEFT))
        .frame(frame)
        .show(|ui| {
            ui.set_min_width(inner_width);
            add_contents(ui)
        })
        .map(|shown| shown.inner)
}

/// Detail window for the task and note editors. By default it floats over the page (movable,
/// resizable, no scrim, the list stays usable); the title bar pins it as a right-hand column,
/// minimizes it to a small bar or maximizes it. Narrow windows get a sheet over a scrim. Call it
/// before the page's `CentralPanel` so a pinned column takes its width first.
pub(super) fn detail_pane(
    root: &mut egui::Ui,
    pal: &ThemePalette,
    id: Id,
    spec: &PaneSpec,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Pane {
    let ctx = &root.ctx().clone();
    let state_id = pane_state_id(spec.kind);
    let mut state: PaneState = ctx
        .data(|data| data.get_temp(state_id))
        .unwrap_or(PaneState { pinned: spec.default_pinned, ..PaneState::default() });
    let was_maximized = state.maximized;
    let screen = ctx.content_rect();
    // Side panels drawn before this call (the navigation rail) are already taken out.
    let page = root.available_rect_before_wrap();
    let sheet = screen.width() < SHEET_BELOW;
    let dock_ok = screen.width() >= DOCK_MIN_SCREEN;
    let mut closed = false;
    let mut action = false;
    let mut shown = true;
    let mut contents = Some(add_contents);
    let max_content = spec.max_content;
    let mut body = |ui: &mut egui::Ui| {
        let side = responsive::readable_margin(ui.available_width(), PANE_PAD, max_content);
        egui::Frame::new().inner_margin(Margin::symmetric(0, PANE_PAD as i8)).show(ui, |ui| {
            // `Margin` stops at 127 points; the side margin of a wide window is larger.
            let rect = ui.available_rect_before_wrap().shrink2(Vec2::new(side, 0.0));
            let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                if let Some(contents) = contents.take() {
                    contents(ui);
                }
            });
            ui.expand_to_include_x(shown.response.rect.right() + side);
        });
    };
    let separator = |ui: &mut egui::Ui| {
        let rect = ui.available_rect_before_wrap();
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, pal.border));
    };
    if sheet {
        egui::Area::new(id.with("scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                ui.painter().rect_filled(rect, CornerRadius::ZERO, pal.scrim);
                closed |= response.clicked();
            });
        let size = (screen.size() - Vec2::splat(2.0 * DRAWER_MARGIN)).max(Vec2::splat(200.0));
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min + Vec2::splat(DRAWER_MARGIN))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::from(PANE_ROUNDING))
                    .shadow(ui.visuals().popup_shadow)
                    .stroke_inside()
                    .show(ui, |ui| {
                        ui.set_min_size(size);
                        ui.set_max_size(size);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        paint_pane_tint(ui, spec.tint, PANE_ROUNDING);
                        let (close, act) = pane_title_bar(ui, pal, spec, &mut state, false, false);
                        closed |= close;
                        action |= act;
                        separator(ui);
                        body(ui);
                    });
            });
    } else if state.pinned && dock_ok {
        egui::Panel::right(Id::unique(("detail_pane_dock", spec.kind)))
            .exact_size(DRAWER_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(pal.bg_elevated).stroke(Stroke::new(1.0_f32, pal.border)).stroke_inside())
            .show(root, |ui| super::responsive::fixed_panel_body(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                paint_pane_tint(ui, spec.tint, 0.0);
                let (close, act) = pane_title_bar(ui, pal, spec, &mut state, true, dock_ok);
                        closed |= close;
                        action |= act;
                separator(ui);
                body(ui);
            }));
    } else if state.minimized {
        shown = false;
        egui::Area::new(id.with("minimized"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(screen.right_bottom() - Vec2::splat(PANE_PAD))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::from(PANE_ROUNDING))
                    .shadow(ui.visuals().popup_shadow)
                    .inner_margin(Margin::symmetric(10, 2))
                    .stroke_inside()
                    .show(ui, |ui| {
                        paint_pane_tint(ui, spec.tint, PANE_ROUNDING);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(ICON_SIZE + 4.0), Sense::hover());
                            draw_lucide_icon(ui.painter(), icon_rect.center(), spec.icon, ICON_SIZE, pal.text_secondary);
                            ui.label(one_line(ui, spec.title, role_font_weighted(TextRole::Label, Weight::SemiBold), pal.text_primary, 240.0));
                            if icon_button(ui, pal, lucide::CHEVRON_UP, "Mở lại cửa sổ", true).clicked() {
                                state.minimized = false;
                            }
                            if icon_button(ui, pal, lucide::X, "Đóng", true).clicked() {
                                closed = true;
                            }
                        });
                    });
            });
    } else {
        let frame = egui::Frame::new()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::from(PANE_ROUNDING))
            .shadow(ctx.global_style().visuals.popup_shadow)
            .stroke_inside();
        let window_id = Id::unique(("detail_pane_window", spec.kind));
        let window = egui::Window::new(spec.title).title_bar(false).collapsible(false).constrain_to(page).frame(frame);
        let window = if state.maximized {
            window.id(window_id.with("maximized")).fixed_rect(page.shrink(PANE_PAD)).resizable(false).movable(false)
        } else {
            let preferred = Vec2::new(spec.width, (page.height() * 0.85).min(860.0));
            let max_width = spec.max_content + 2.0 * PANE_PAD;
            let rect = responsive::floating_pane_rect(page, PANE_PAD, state.normal, preferred, max_width);
            window
                .id(window_id.with(state.generation))
                .resizable(true)
                .min_size(responsive::MIN_FLOATING_PANE.min(rect.size()))
                .max_size(Vec2::new(max_width, page.height() - 2.0 * PANE_PAD))
                .default_rect(rect)
        };
        let floating = !state.maximized;
        let shown_window = window.show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            paint_pane_tint(ui, spec.tint, PANE_ROUNDING);
            let (close, act) = pane_title_bar(ui, pal, spec, &mut state, true, dock_ok);
                        closed |= close;
                        action |= act;
            separator(ui);
            body(ui);
        });
        if floating {
            if let Some(shown_window) = shown_window {
                state.normal = Some(shown_window.response.rect);
            }
        }
    }
    if was_maximized && !state.maximized {
        state.generation = state.generation.wrapping_add(1);
    }
    ctx.data_mut(|data| data.insert_temp(state_id, state));
    Pane { closed, shown, action }
}

/// Text and state of a `confirm_dialog`.
pub(super) struct Confirm<'a> {
    pub(super) title: &'a str,
    pub(super) body: &'a str,
    pub(super) confirm: &'a str,
    pub(super) cancel: &'a str,
    pub(super) danger: bool,
    pub(super) enabled: bool,
    /// Third button, drawn as the primary action at the right ("Lưu" next to "Bỏ thay đổi").
    pub(super) alternate: Option<&'a str>,
}

/// Button a `dialog` was closed with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DialogChoice {
    Confirm,
    Cancel,
    Alternate,
}

/// Centered confirmation over a scrim: title, body, a cancel button and the confirming one
/// (danger-filled when `danger`). Escape cancels. Returns `Some(true)` on confirm and
/// `Some(false)` on cancel.
pub(super) fn confirm_dialog(ctx: &egui::Context, pal: &ThemePalette, id: Id, spec: &Confirm) -> Option<bool> {
    dialog(ctx, pal, id, spec).map(|choice| choice == DialogChoice::Confirm)
}

/// `confirm_dialog` with the optional third button; the alternate is the primary action.
pub(super) fn dialog(ctx: &egui::Context, pal: &ThemePalette, id: Id, spec: &Confirm) -> Option<DialogChoice> {
    let screen = ctx.content_rect();
    let width = 400.0_f32.min(screen.width() - 32.0).max(200.0);
    let height = ctx.data(|data| data.get_temp::<f32>(id)).unwrap_or(160.0);
    let mut answer = None;
    egui::Area::new(id)
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, pal.scrim);
            let card = Rect::from_center_size(screen.center(), Vec2::new(width, height));
            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card).layout(egui::Layout::top_down(egui::Align::Min)));
            let frame = egui::Frame::new()
                .fill(pal.bg_elevated)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(12))
                .shadow(card_ui.visuals().popup_shadow)
                .inner_margin(Margin::same(20))
                .stroke_inside()
                .show(&mut card_ui, |ui| {
                    ui.set_width(width - 40.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);
                    ui.label(RichText::new(spec.title).font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
                    ui.label(RichText::new(spec.body).role(TextRole::Body).color(pal.text_secondary));
                    ui.add_space(4.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(alternate) = spec.alternate {
                            if primary_button(ui, pal, alternate, spec.enabled).clicked() {
                                answer = Some(DialogChoice::Alternate);
                            }
                            if secondary_button(ui, pal, spec.cancel, true).clicked() {
                                answer = Some(DialogChoice::Cancel);
                            }
                            let confirm = if spec.danger {
                                danger_button(ui, pal, spec.confirm, spec.enabled)
                            } else {
                                secondary_button(ui, pal, spec.confirm, spec.enabled)
                            };
                            if confirm.clicked() {
                                answer = Some(DialogChoice::Confirm);
                            }
                            return;
                        }
                        let confirm = if spec.danger {
                            danger_button(ui, pal, spec.confirm, spec.enabled)
                        } else {
                            primary_button(ui, pal, spec.confirm, spec.enabled)
                        };
                        if confirm.clicked() {
                            answer = Some(DialogChoice::Confirm);
                        }
                        if secondary_button(ui, pal, spec.cancel, true).clicked() {
                            answer = Some(DialogChoice::Cancel);
                        }
                    });
                });
            let measured = frame.response.rect.height();
            if (measured - height).abs() > 0.5 {
                ui.ctx().data_mut(|data| data.insert_temp(id, measured));
                ui.ctx().request_repaint();
            }
        });
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        answer = Some(DialogChoice::Cancel);
    }
    answer
}

/// One value inside a property tile: a label color dot, a person's initials, or plain text.
pub(super) struct TilePart {
    pub(super) dot: Option<Color32>,
    pub(super) avatar: Option<String>,
    pub(super) text: String,
}

impl TilePart {
    pub(super) fn text(text: impl Into<String>) -> Self {
        Self { dot: None, avatar: None, text: text.into() }
    }

    pub(super) fn dot(color: Color32, text: impl Into<String>) -> Self {
        Self { dot: Some(color), avatar: None, text: text.into() }
    }

    pub(super) fn avatar(name: &str) -> Self {
        Self { dot: None, avatar: Some(name.to_owned()), text: String::new() }
    }
}

const TILE_HEIGHT: f32 = 30.0;
const TILE_PAD_X: f32 = 10.0;
const TILE_TEXT_MAX: f32 = 220.0;
const AVATAR_SMALL: f32 = 20.0;
const ADD_CHIP_HEIGHT: f32 = 28.0;

/// Property tile of a detail pane: a small caption above a filled pill with the value
/// ("Hạn" over "Hôm nay 17:00 · còn 2 giờ"). Clicking the pill opens its editor in a popover.
/// `key` names the popover; the matching `add_popover` chip of the "Thêm" row shares it.
pub(super) fn tile_popover(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    key: &str,
    caption: &str,
    parts: &[TilePart],
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Popover {
    let popup_id = Id::unique(("property_popover", key));
    let anchor = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(RichText::new(caption).font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
            tile(ui, pal, caption, parts)
        })
        .inner;
    popover_below(ui, popup_id, &anchor, 240.0, add_contents)
}

/// Lay out `text` on one line, cut with "…" past `max_width`.
pub(super) fn one_line(ui: &egui::Ui, text: &str, font: egui::FontId, color: Color32, max_width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn tile(ui: &mut egui::Ui, pal: &ThemePalette, caption: &str, parts: &[TilePart]) -> egui::Response {
    let font = role_font(TextRole::Label);
    let galleys: Vec<_> = parts
        .iter()
        .map(|part| (!part.text.is_empty()).then(|| one_line(ui, &part.text, font.clone(), pal.text_primary, TILE_TEXT_MAX)))
        .collect();
    let mut width = 2.0 * TILE_PAD_X;
    for (index, (part, galley)) in parts.iter().zip(&galleys).enumerate() {
        if index > 0 {
            width += if part.avatar.is_some() && parts[index - 1].avatar.is_some() { -4.0 } else { 8.0 };
        }
        if part.dot.is_some() {
            width += CHIP_DOT + 6.0;
        }
        if part.avatar.is_some() {
            width += AVATAR_SMALL;
        }
        if let Some(galley) = galley {
            width += galley.size().x;
        }
    }
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width.min(ui.available_width().max(60.0)), TILE_HEIGHT), Sense::click());
    let value: Vec<&str> = parts.iter().map(|part| part.avatar.as_deref().unwrap_or(part.text.as_str())).collect();
    let name = format!("{caption}: {}", value.join(", "));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &name));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().with_clip_rect(rect);
        let fill = if response.hovered() { pal.bg_hover } else { pal.bg_input_track };
        painter.rect_filled(rect, CornerRadius::same(8), fill);
        let mut x = rect.left() + TILE_PAD_X;
        let y = rect.center().y;
        for (index, (part, galley)) in parts.iter().zip(galleys).enumerate() {
            if index > 0 {
                x += if part.avatar.is_some() && parts[index - 1].avatar.is_some() { -4.0 } else { 8.0 };
            }
            if let Some(dot) = part.dot {
                painter.circle_filled(Pos2::new(x + CHIP_DOT * 0.5, y), CHIP_DOT * 0.5, dot);
                x += CHIP_DOT + 6.0;
            }
            if let Some(name) = &part.avatar {
                paint_avatar(&painter, pal, Pos2::new(x + AVATAR_SMALL * 0.5, y), AVATAR_SMALL, name, fill);
                x += AVATAR_SMALL;
            }
            if let Some(galley) = galley {
                let size = galley.size();
                painter.galley(Pos2::new(x, y - size.y * 0.5), galley, pal.text_primary);
                x += size.x;
            }
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

/// "+ Ngày bắt đầu" chip of a pane's "Thêm" row; opens the same popover as the tile it adds.
pub(super) fn add_popover(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    key: &str,
    text: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Popover {
    let popup_id = Id::unique(("property_popover", key));
    let anchor = add_chip(ui, pal, text);
    popover_below(ui, popup_id, &anchor, 240.0, add_contents)
}

/// Dashed "+ text" chip for adding a property that is not set yet.
pub(super) fn add_chip(ui: &mut egui::Ui, pal: &ThemePalette, text: &str) -> egui::Response {
    let label = format!("+ {text}");
    let galley = ui.painter().layout_no_wrap(label.clone(), role_font(TextRole::Label), pal.text_secondary);
    let size = Vec2::new(galley.size().x + 2.0 * CHIP_PAD_X, ADD_CHIP_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(11), pal.bg_hover);
        }
        dashed_outline(ui.painter(), rect, 11.0, Stroke::new(1.0_f32, with_alpha(pal.text_muted, 150)));
        ui.painter().galley(rect.center() - galley.size() * 0.5, galley, pal.text_secondary);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Dashed outline of a rounded rectangle (add chips, the "Thêm tệp" tile).
fn dashed_outline(painter: &egui::Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let r = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
    let corners = [
        (rect.right_top() + Vec2::new(-r, r), -90.0_f32),
        (rect.right_bottom() + Vec2::new(-r, -r), 0.0),
        (rect.left_bottom() + Vec2::new(r, -r), 90.0),
        (rect.left_top() + Vec2::new(r, r), 180.0),
    ];
    let mut points = Vec::with_capacity(4 * 7 + 1);
    for (center, start) in corners {
        for step in 0..=6 {
            let angle = (start + 15.0 * step as f32).to_radians();
            points.push(center + r * Vec2::new(angle.cos(), angle.sin()));
        }
    }
    if let Some(first) = points.first().copied() {
        points.push(first);
    }
    painter.extend(egui::Shape::dashed_line(&points, stroke, 4.0, 3.0));
}

/// Initials of `name` in a colored circle (related people, source cards).
pub(super) fn avatar(ui: &mut egui::Ui, pal: &ThemePalette, name: &str, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_avatar(ui.painter(), pal, rect.center(), size, name, pal.bg_elevated);
    response.on_hover_text(name)
}

/// `ring` separates overlapping avatars with the surface color behind them.
pub(super) fn paint_avatar(painter: &egui::Painter, pal: &ThemePalette, center: Pos2, size: f32, name: &str, ring: Color32) {
    painter.circle(center, size * 0.5, avatar_color_for(name, false), Stroke::new(1.5_f32, ring));
    let font = if size >= 28.0 { role_font_weighted(TextRole::Label, Weight::SemiBold) } else { role_font_weighted(TextRole::Caption, Weight::SemiBold) };
    painter.text(center, egui::Align2::CENTER_CENTER, avatar_initials(name), font, pal.primary_fg);
}

/// Body of a date popover (Hạn, Bắt đầu, Thời gian): quick picks, an optional clear chip, the
/// month grid and a "Giờ" box that also reads "mai 9h" or "20/12 17:00". Edits `text` (in
/// `date_pick::FIELD_FORMAT`, empty once cleared) in place; returns true when it changed.
pub(super) fn date_editor(ui: &mut egui::Ui, pal: &ThemePalette, key: &str, text: &mut String, clear: Option<&str>) -> bool {
    #[derive(Clone)]
    struct EditorState {
        month: chrono::NaiveDate,
        time: String,
        source: String,
    }
    let id = ui.make_persistent_id(("date_editor", key));
    let today = chrono::Local::now().date_naive();
    let current = date_pick::parse_field(text);
    let mut state = ui
        .data(|data| data.get_temp::<EditorState>(id))
        .filter(|state| state.source == *text)
        .unwrap_or_else(|| EditorState {
            month: date_pick::month_start(current.map_or(today, |moment| moment.date())),
            time: current.map(|moment| moment.format("%H:%M").to_string()).unwrap_or_default(),
            source: text.clone(),
        });
    let selected = current.map(|moment| moment.date());
    let fallback = current.map_or_else(date_pick::default_time, |moment| moment.time());
    let mut value = None;
    ui.set_width(7.0 * DAY_CELL);
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 8.0);
    ui.horizontal_wrapped(|ui| {
        for (label, date) in date_pick::quick_picks(today) {
            if filter_chip(ui, pal, selected == Some(date), label, None).clicked() {
                value = Some(date_pick::format_field(date.and_time(fallback)));
            }
        }
        if let Some(clear) = clear {
            if current.is_some() && filter_chip(ui, pal, false, clear, None).clicked() {
                value = Some(String::new());
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(date_pick::month_title(state.month)).role(TextRole::Body).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, pal, lucide::CHEVRON_RIGHT, "Tháng sau", true).clicked() {
                state.month = date_pick::shift_month(state.month, 1).unwrap_or(state.month);
            }
            if icon_button(ui, pal, lucide::CHEVRON_LEFT, "Tháng trước", true).clicked() {
                state.month = date_pick::shift_month(state.month, -1).unwrap_or(state.month);
            }
        });
    });
    egui::Grid::new(id.with("days")).spacing(Vec2::ZERO).min_col_width(DAY_CELL).show(ui, |ui| {
        for title in date_pick::WEEKDAYS {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(DAY_CELL, 20.0), Sense::hover());
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, title, role_font(TextRole::Caption), pal.text_muted);
        }
        ui.end_row();
        for week in date_pick::month_grid(state.month).chunks(7) {
            for day in week {
                if day_cell(ui, pal, *day, state.month, selected == Some(*day), *day == today).clicked() {
                    let time = date_pick::parse_time(&state.time).unwrap_or(fallback);
                    value = Some(date_pick::format_field(day.and_time(time)));
                }
            }
            ui.end_row();
        }
    });
    let mut typed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Giờ").role(TextRole::Label).color(pal.text_secondary));
        typed = ui
            .add(egui::TextEdit::singleline(&mut state.time).hint_text("17:00").desired_width(ui.available_width()))
            .named("Giờ hoặc ngày giờ")
            .changed();
    });
    let understood = if state.time.trim().is_empty() {
        None
    } else if let Some(time) = date_pick::parse_time(&state.time) {
        Some(selected.unwrap_or(today).and_time(time))
    } else {
        let parsed = super::task_quick_add::parse(&state.time, today, &[]);
        if parsed.title.is_empty() { parsed.due(today, fallback) } else { None }
    };
    if typed {
        if let Some(moment) = understood {
            value = Some(date_pick::format_field(moment));
        }
    }
    let hint = if understood.is_none() && !state.time.trim().is_empty() { "Chưa hiểu. Gõ được: mai 9h, 20/12 17:00" } else { "Gõ được: mai 9h, 20/12 17:00" };
    ui.label(RichText::new(hint).role(TextRole::Caption).color(pal.text_muted));
    let changed = value.as_ref().is_some_and(|value| value != text);
    if let Some(value) = value {
        if !typed {
            state.time = date_pick::parse_field(&value).map(|moment| moment.format("%H:%M").to_string()).unwrap_or_default();
        }
        if let Some(moment) = date_pick::parse_field(&value) {
            state.month = date_pick::month_start(moment.date());
        }
        *text = value;
    }
    state.source = text.clone();
    ui.data_mut(|data| data.insert_temp(id, state));
    changed
}

/// Split primary button ("Tạo ▾"): the text runs the main action, the arrow opens `menu`.
pub(super) fn split_button(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    text: &str,
    enabled: bool,
    menu: impl FnOnce(&mut egui::Ui),
) -> (egui::Response, Popover) {
    ui.add_enabled_ui(enabled, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let fill = if enabled { pal.primary } else { pal.primary.gamma_multiply(0.45) };
        let galley = ui.painter().layout_no_wrap(text.to_owned(), role_font_weighted(TextRole::Body, Weight::SemiBold), pal.primary_fg);
        let main_width = galley.size().x + 2.0 * BUTTON_PAD_X;
        let (whole, _) = ui.allocate_exact_size(Vec2::new(main_width + 26.0, CONTROL_HEIGHT), Sense::hover());
        let main_rect = Rect::from_min_size(whole.min, Vec2::new(main_width, CONTROL_HEIGHT));
        let arrow_rect = Rect::from_min_max(Pos2::new(main_rect.right(), whole.top()), whole.max);
        let main = ui.interact(main_rect, ui.scope_id().with(("split_main", text)), Sense::click());
        main.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
        let arrow = ui.interact(arrow_rect, ui.scope_id().with(("split_arrow", text)), Sense::click());
        let menu_name = format!("Chọn loại để {}", text.to_lowercase());
        arrow.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &menu_name));
        if ui.is_rect_visible(main_rect.union(arrow_rect)) {
            let painter = ui.painter();
            let left = CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 };
            let right = CornerRadius { nw: 0, sw: 0, ne: 8, se: 8 };
            painter.rect_filled(main_rect, left, fill);
            painter.rect_filled(arrow_rect, right, fill);
            if enabled && main.hovered() {
                painter.rect_filled(main_rect, left, hover_overlay(pal));
            }
            if enabled && arrow.hovered() {
                painter.rect_filled(arrow_rect, right, hover_overlay(pal));
            }
            painter.vline(arrow_rect.left(), arrow_rect.y_range().shrink(7.0), Stroke::new(1.0_f32, with_alpha(pal.primary_fg, 110)));
            painter.galley(main_rect.center() - galley.size() * 0.5, galley, pal.primary_fg);
            draw_lucide_icon(painter, arrow_rect.center(), lucide::CHEVRON_DOWN, 14.0, pal.primary_fg);
        }
        let arrow = arrow.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&menu_name);
        let popup_id = ui.make_persistent_id(("split_button", text));
        let popover = popover_below(ui, popup_id, &arrow, 200.0, menu);
        (main.on_hover_cursor(CursorIcon::PointingHand), popover)
    })
    .inner
}

/// Row of a popover menu: optional icon, text and a right-aligned shortcut hint. `danger`
/// paints destructive items in the danger color.
pub(super) fn menu_item(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    icon: Option<&str>,
    text: &str,
    shortcut: Option<&str>,
    enabled: bool,
    danger: bool,
) -> egui::Response {
    let width = ui.available_width().max(180.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, CONTROL_HEIGHT), if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if enabled && response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(6), pal.bg_hover);
        }
        let color = match (enabled, danger) {
            (false, _) => pal.text_muted,
            (true, true) => pal.danger_text,
            (true, false) => pal.text_primary,
        };
        let mut x = rect.left() + 8.0;
        if let Some(icon) = icon {
            draw_lucide_icon(painter, Pos2::new(x + 8.0, rect.center().y), icon, 15.0, if danger { color } else { pal.text_secondary });
            x += 24.0;
        }
        painter.text(Pos2::new(x, rect.center().y), egui::Align2::LEFT_CENTER, text, role_font(TextRole::Body), color);
        if let Some(shortcut) = shortcut {
            painter.text(Pos2::new(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, shortcut, role_font(TextRole::Caption), pal.text_muted);
        }
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// What a file tile shows: a kind badge ("DOC", "XLS") or a thumbnail, the name and a detail
/// line ("248 KB · Mở tệp").
pub(super) struct FileTile<'a> {
    pub(super) kind: &'a str,
    pub(super) name: &'a str,
    pub(super) detail: &'a str,
    pub(super) texture: Option<&'a egui::TextureHandle>,
}

/// Clicks on a file tile this frame.
pub(super) struct FileTileResponse {
    pub(super) open: bool,
    pub(super) remove: bool,
    pub(super) id: Id,
}

const FILE_TILE_HEIGHT: f32 = 52.0;

/// Attachment tile of the pane's file grid; the body opens the file, ✕ removes it.
pub(super) fn file_tile(ui: &mut egui::Ui, pal: &ThemePalette, width: f32, tile: &FileTile, removable: bool) -> FileTileResponse {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, FILE_TILE_HEIGHT), Sense::click());
    let name = format!("Mở tệp {}", tile.name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &name));
    let remove_rect = Rect::from_center_size(Pos2::new(rect.right() - 18.0, rect.center().y), Vec2::splat(24.0));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if response.hovered() { pal.bg_hover } else { pal.bg_elevated };
        painter.rect(rect, CornerRadius::same(8), fill, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        let badge = Rect::from_min_size(rect.left_top() + Vec2::new(8.0, 8.0), Vec2::splat(36.0));
        match tile.texture {
            Some(texture) => {
                let image = egui::Image::new(texture).corner_radius(CornerRadius::same(6)).fit_to_exact_size(badge.size());
                image.paint_at(ui, badge);
            }
            None => {
                painter.rect_filled(badge, CornerRadius::same(6), pal.bg_input_track);
                painter.text(badge.center(), egui::Align2::CENTER_CENTER, tile.kind, role_font_weighted(TextRole::Caption, Weight::SemiBold), pal.text_secondary);
            }
        }
        let text_left = badge.right() + 10.0;
        let text_width = (remove_rect.left() - text_left - 4.0).max(16.0);
        let title = one_line(ui, tile.name, role_font(TextRole::Label), pal.text_primary, text_width);
        let detail = one_line(ui, tile.detail, role_font(TextRole::Caption), pal.text_muted, text_width);
        painter.galley(Pos2::new(text_left, rect.center().y - title.size().y), title, pal.text_primary);
        painter.galley(Pos2::new(text_left, rect.center().y + 1.0), detail, pal.text_muted);
    }
    let remove = removable
        && ui
            .put(remove_rect, egui::Button::new(RichText::new(lucide::X).font(icon_font(13.0)).color(pal.text_muted)).frame(false))
            .on_hover_text_named(format!("Gỡ tệp {}", tile.name))
            .clicked();
    let response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tile.name);
    FileTileResponse { open: response.clicked() && !remove, remove, id: response.id }
}

/// Last tile of the file grid: dashed, "Thêm hoặc kéo thả tệp".
pub(super) fn add_file_tile(ui: &mut egui::Ui, pal: &ThemePalette, width: f32, text: &str, enabled: bool) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, FILE_TILE_HEIGHT), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
        if ui.is_rect_visible(rect) {
            if enabled && response.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(8), pal.bg_hover);
            }
            dashed_outline(ui.painter(), rect, 8.0, Stroke::new(1.0_f32, with_alpha(pal.text_muted, 150)));
            let color = if enabled { pal.text_secondary } else { pal.text_muted };
            let galley = one_line(ui, &format!("{} {text}", lucide::PLUS), role_font(TextRole::Label), color, rect.width() - 16.0);
            ui.painter().galley(rect.center() - galley.size() * 0.5, galley, color);
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    })
    .inner
}

/// Short kind badge for a file name: "DOC", "XLS", "PDF", "ẢNH" or the extension itself.
pub(super) fn file_kind(name: &str, is_image: bool) -> String {
    if is_image {
        return "ẢNH".into();
    }
    let extension = name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "doc" | "docx" | "odt" | "rtf" => "DOC".into(),
        "xls" | "xlsx" | "ods" | "csv" => "XLS".into(),
        "ppt" | "pptx" | "odp" => "PPT".into(),
        "pdf" => "PDF".into(),
        "zip" | "rar" | "7z" => "ZIP".into(),
        "" => "TỆP".into(),
        other => other.chars().take(4).collect::<String>().to_uppercase(),
    }
}

/// Lay out equal-width tiles two to a row; `add` gets each slot's width.
pub(super) fn tile_grid(ui: &mut egui::Ui, count: usize, mut add: impl FnMut(&mut egui::Ui, usize, f32)) {
    const GAP: f32 = 8.0;
    let columns = if ui.available_width() >= 300.0 { 2 } else { 1 };
    let width = ((ui.available_width() - GAP * (columns as f32 - 1.0)) / columns as f32).floor();
    let mut index = 0;
    while index < count {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for _ in 0..columns {
                if index < count {
                    add(ui, index, width);
                    index += 1;
                }
            }
        });
    }
}
