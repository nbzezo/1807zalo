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
/// Label column of a property row, and the width below which rows stack instead.
const PROPERTY_LABEL_WIDTH: f32 = 136.0;
const PROPERTY_STACK_BELOW: f32 = 360.0;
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
    action_button(ui, pal, text, enabled, ButtonKind::Primary)
}

/// Any other text action (Hủy, Tải lại…): elevated surface with a 1px border.
pub(super) fn secondary_button(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, enabled: bool) -> egui::Response {
    action_button(ui, pal, text, enabled, ButtonKind::Secondary)
}

/// Destructive confirmation (Xóa vĩnh viễn, Bỏ thay đổi): danger fill, white semibold text.
pub(super) fn danger_button(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, enabled: bool) -> egui::Response {
    action_button(ui, pal, text, enabled, ButtonKind::Danger)
}

fn action_button(ui: &mut egui::Ui, pal: &ThemePalette, text: &str, enabled: bool, kind: ButtonKind) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (weight, color) = match kind {
            ButtonKind::Primary | ButtonKind::Danger => (Weight::SemiBold, pal.primary_fg),
            ButtonKind::Secondary if enabled => (Weight::Regular, pal.text_primary),
            ButtonKind::Secondary => (Weight::Regular, pal.text_muted),
        };
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), role_font_weighted(TextRole::Body, weight), color);
        let size = Vec2::new(galley.size().x + 2.0 * BUTTON_PAD_X, CONTROL_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
        let hovered = enabled && response.hovered();
        if ui.is_rect_visible(rect) {
            let rounding = Rounding::same(8.0);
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
                    painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, pal.border));
                }
            }
            painter.galley(rect.center() - galley.size() * 0.5, galley, color);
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
                ui.painter().rect_filled(rect, Rounding::same(6.0), pal.bg_hover);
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
    ui.painter().rect_filled(track, Rounding::same(8.0), pal.bg_input_track);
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
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), selected, *label)
        });
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
        let painter = ui.painter();
        if selected {
            let fill = if pal.is_dark { pal.bg_hover } else { pal.bg_elevated };
            painter.rect(rect, Rounding::same(6.0), fill, Stroke::new(1.0_f32, pal.border));
        } else if response.hovered() {
            painter.rect_filled(rect, Rounding::same(6.0), pal.text_primary.gamma_multiply(0.06));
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

/// One labelled line of a detail form: a muted label column, then the value. Below
/// `PROPERTY_STACK_BELOW` the label sits above the value instead.
pub(super) fn property_row<R>(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    label: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let text = RichText::new(label).role(TextRole::Label).color(pal.text_muted);
    if ui.available_width() < PROPERTY_STACK_BELOW {
        ui.label(text);
        return add_contents(ui);
    }
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(PROPERTY_LABEL_WIDTH, CONTROL_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_size(Vec2::new(PROPERTY_LABEL_WIDTH, CONTROL_HEIGHT));
                ui.label(text);
            },
        );
        add_contents(ui)
    })
    .inner
}

/// State of a date-time field this frame. `popup_open` lets the caller treat the calendar like
/// an open menu, so Escape closes the popup before the surrounding editor. Edits land in the
/// caller's string; editors detect them by comparing their content.
pub(super) struct DateField {
    pub(super) popup_open: bool,
}

/// Month shown and time typed in an open popup, kept between frames.
#[derive(Clone)]
struct PickerState {
    month: chrono::NaiveDate,
    time: String,
}

/// Text field in `date_pick::FIELD_FORMAT` with a calendar button. Typing still works; the
/// popup adds quick picks, a six-week month grid and a time box, and writes back the same text.
pub(super) fn date_time_field(ui: &mut egui::Ui, pal: &ThemePalette, text: &mut String, name: &str) -> DateField {
    let popup_id = ui.make_persistent_id(("date_time_popup", name));
    let was_open = ui.memory(|memory| memory.is_popup_open(popup_id));
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let spacing = ui.spacing().item_spacing.x;
        ui.add(
            egui::TextEdit::singleline(text)
                .hint_text("DD/MM/YYYY HH:MM")
                .desired_width((ui.available_width() - CONTROL_HEIGHT - spacing).max(80.0)),
        )
        .named(name);
        let button = icon_button(ui, pal, lucide::CALENDAR, &format!("Chọn ngày giờ: {name}"), ui.is_enabled());
        if button.clicked() {
            let today = chrono::Local::now().date_naive();
            let state = PickerState {
                month: date_pick::month_start(date_pick::parse_field(text).map_or(today, |moment| moment.date())),
                time: date_pick::initial_time(text).format("%H:%M").to_string(),
            };
            ui.data_mut(|data| data.insert_temp(popup_id, state));
            ui.memory_mut(|memory| memory.toggle_popup(popup_id));
        }
        button
    });
    // Anchored to the calendar button so the popup keeps the grid's width, not the field's.
    let anchor = row.inner;
    let picked = egui::popup::popup_below_widget(
        ui,
        popup_id,
        &anchor,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| picker_body(ui, pal, popup_id, text),
    );
    if let Some(Some(value)) = picked {
        *text = value;
    }
    DateField {
        popup_open: was_open || ui.memory(|memory| memory.is_popup_open(popup_id)),
    }
}

/// Popup contents; returns the new field text when the user picked a day or edited the time.
fn picker_body(ui: &mut egui::Ui, pal: &ThemePalette, popup_id: Id, text: &str) -> Option<String> {
    let today = chrono::Local::now().date_naive();
    let mut state = ui.data(|data| data.get_temp::<PickerState>(popup_id)).unwrap_or_else(|| PickerState {
        month: date_pick::month_start(today),
        time: date_pick::default_time().format("%H:%M").to_string(),
    });
    let selected = date_pick::parse_field(text).map(|moment| moment.date());
    let mut picked_day = None;
    let mut close = false;
    ui.set_width(7.0 * DAY_CELL);
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 8.0);
    ui.horizontal_wrapped(|ui| {
        for (label, date) in date_pick::quick_picks(today) {
            if filter_chip(ui, pal, selected == Some(date), label, None).clicked() {
                picked_day = Some(date);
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
    egui::Grid::new(popup_id.with("days"))
        .spacing(Vec2::ZERO)
        .min_col_width(DAY_CELL)
        .show(ui, |ui| {
            for title in date_pick::WEEKDAYS {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(DAY_CELL, 20.0), Sense::hover());
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    title,
                    role_font(TextRole::Caption),
                    pal.text_muted,
                );
            }
            ui.end_row();
            for week in date_pick::month_grid(state.month).chunks(7) {
                for day in week {
                    if day_cell(ui, pal, *day, state.month, selected == Some(*day), *day == today).clicked() {
                        picked_day = Some(*day);
                    }
                }
                ui.end_row();
            }
        });
    let mut time_edited = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Giờ").role(TextRole::Label).color(pal.text_secondary));
        time_edited = ui
            .add(egui::TextEdit::singleline(&mut state.time).desired_width(64.0).hint_text("HH:MM"))
            .named("Giờ")
            .changed();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = secondary_button(ui, pal, "Xong", true).clicked();
        });
    });
    if date_pick::parse_time(&state.time).is_none() && !state.time.trim().is_empty() {
        ui.label(RichText::new("Giờ chưa đúng dạng, ví dụ 17:00 hoặc 9h30.").role(TextRole::Caption).color(pal.danger_text));
    }
    let value = picked_day
        .or_else(|| selected.filter(|_| time_edited && date_pick::parse_time(&state.time).is_some()))
        .map(|date| date_pick::compose(date, &state.time, date_pick::default_time()));
    if let Some(date) = picked_day {
        state.month = date_pick::month_start(date);
    }
    ui.data_mut(|data| data.insert_temp(popup_id, state));
    if close {
        ui.memory_mut(|memory| memory.close_popup());
    }
    value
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
            egui::WidgetType::SelectableLabel,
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
            painter.rect_filled(circle, Rounding::same(COMPACT_HEIGHT * 0.5), pal.primary);
            pal.primary_fg
        } else {
            if response.hovered() {
                painter.rect_filled(circle, Rounding::same(COMPACT_HEIGHT * 0.5), pal.bg_hover);
            }
            if today {
                painter.rect_stroke(circle, Rounding::same(COMPACT_HEIGHT * 0.5), Stroke::new(1.0_f32, pal.primary_text));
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
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(80.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(lucide::SEARCH).font(icon_font(14.0)).color(pal.text_muted));
                ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(false)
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
        ui.memory_mut(|memory| memory.toggle_popup(popup_id));
    }
    egui::popup::popup_below_widget(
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
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), selected, label)
    });
    if ui.is_rect_visible(rect) {
        let rounding = Rounding::same(11.0);
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, rounding, pal.bg_selected);
        } else {
            let fill = if response.hovered() { pal.bg_hover } else { Color32::TRANSPARENT };
            painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, pal.border));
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
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, value, name));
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
    egui::Frame::none()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(12.0, 6.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
        announce_live(ui.ctx(), ui.id().with(("notice", text)), text, true);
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
        Rounding::same(rounding),
        fill,
        Stroke::new(1.0_f32, stroke),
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
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, active, tooltip));
        if ui.is_rect_visible(rect) {
            if active {
                ui.painter().rect_filled(rect, Rounding::same(6.0), pal.bg_selected);
            } else if enabled && response.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(6.0), pal.bg_hover);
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
    let was_open = ui.memory(|memory| memory.is_popup_open(popup_id));
    if anchor.clicked() {
        ui.memory_mut(|memory| memory.toggle_popup(popup_id));
    }
    egui::popup::popup_below_widget(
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
    Popover { open: was_open || ui.memory(|memory| memory.is_popup_open(popup_id)) }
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
    let open = ui.memory(|memory| memory.is_popup_open(popup_id));
    let anchor = icon_toggle(ui, pal, icon, tooltip, active || open, enabled);
    popover_below(ui, popup_id, &anchor, 220.0, add_contents)
}

/// Property badge of a detail pane ("Trạng thái: Đang làm", "Nhãn", "Nhắc & lặp"): a pill
/// with a leading icon that opens its editor in a popover. `set` draws it filled, an unset
/// property is outlined so the row reads as "add this".
pub(super) fn badge_popover(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    icon: &str,
    text: &str,
    set: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Popover {
    let popup_id = ui.make_persistent_id(("badge_popover", icon));
    let anchor = badge(ui, pal, icon, text, set, None);
    popover_below(ui, popup_id, &anchor, 240.0, add_contents)
}

/// Badge body shared by `badge_popover` and read-only badges; `dot` leads with a label color.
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let rounding = Rounding::same(11.0);
        let painter = ui.painter();
        let fill = match (set, response.hovered()) {
            (_, true) => pal.bg_hover,
            (true, false) => pal.bg_input_track,
            (false, false) => Color32::TRANSPARENT,
        };
        let stroke = if set { Stroke::NONE } else { Stroke::new(1.0_f32, pal.border) };
        painter.rect(rect, rounding, fill, stroke);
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
    let rounding = Rounding::same(PROGRESS_HEIGHT * 0.5);
    ui.painter().rect_filled(rect, rounding, pal.bg_input_track);
    if total > 0 && done > 0 {
        let fraction = (done.min(total) as f32) / (total as f32);
        let filled = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        ui.painter().rect_filled(filled, rounding, pal.primary);
    }
}

/// Screen width from which a detail pane docks beside its list instead of covering it:
/// navigation rail, a list of at least ~560px and the pane.
const DOCK_MIN_SCREEN: f32 = 1100.0;
const PANE_PAD: f32 = 16.0;

/// How a detail pane was shown this frame.
pub(super) struct Pane {
    /// The scrim behind an overlay pane was clicked; docked panes have none.
    pub(super) scrim_clicked: bool,
}

/// Whether detail panes dock beside the list at this window size.
pub(super) fn pane_docked(ctx: &egui::Context) -> bool {
    ctx.screen_rect().width() >= DOCK_MIN_SCREEN
}

/// Right-hand detail pane for the task and note editors. Wide windows dock it as a side panel
/// so the list stays usable; narrow ones show it over a scrim. Call it before the page's
/// `CentralPanel` so the docked panel takes its width first. `tint` washes the pane with a
/// note color over `bg_elevated`.
pub(super) fn detail_pane(
    ctx: &egui::Context,
    pal: &ThemePalette,
    id: Id,
    tint: Option<Color32>,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Pane {
    let body = |ui: &mut egui::Ui| {
        if let Some(tint) = tint {
            let rect = ui.max_rect().expand(PANE_PAD);
            ui.painter().with_clip_rect(rect).rect_filled(rect, Rounding::ZERO, tint);
        }
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        add_contents(ui)
    };
    if pane_docked(ctx) {
        egui::SidePanel::right(id)
            .exact_width(DRAWER_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(PANE_PAD)),
            )
            .show(ctx, body);
        return Pane { scrim_clicked: false };
    }
    let screen = ctx.screen_rect();
    let mut scrim_clicked = false;
    egui::Area::new(id.with("scrim"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(rect, Rounding::ZERO, pal.scrim);
            scrim_clicked = response.clicked();
        });
    let width = DRAWER_WIDTH.min(screen.width() - DRAWER_MARGIN).max(200.0);
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(screen.right() - width, screen.top()))
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(pal.bg_elevated)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(PANE_PAD))
                .show(ui, |ui| {
                    let size = Vec2::new(width - 2.0 * PANE_PAD, screen.height() - 2.0 * PANE_PAD);
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    body(ui);
                });
        });
    Pane { scrim_clicked }
}

/// Text and state of a `confirm_dialog`.
pub(super) struct Confirm<'a> {
    pub(super) title: &'a str,
    pub(super) body: &'a str,
    pub(super) confirm: &'a str,
    pub(super) cancel: &'a str,
    pub(super) danger: bool,
    pub(super) enabled: bool,
}

/// Centered confirmation over a scrim: title, body, a cancel button and the confirming one
/// (danger-filled when `danger`). Escape cancels. Returns `Some(true)` on confirm and
/// `Some(false)` on cancel.
pub(super) fn confirm_dialog(ctx: &egui::Context, pal: &ThemePalette, id: Id, spec: &Confirm) -> Option<bool> {
    let screen = ctx.screen_rect();
    let width = 380.0_f32.min(screen.width() - 32.0).max(200.0);
    let height = ctx.data(|data| data.get_temp::<f32>(id)).unwrap_or(160.0);
    let mut answer = None;
    egui::Area::new(id)
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(rect, Rounding::ZERO, pal.scrim);
            let card = Rect::from_center_size(screen.center(), Vec2::new(width, height));
            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card).layout(egui::Layout::top_down(egui::Align::Min)));
            let frame = egui::Frame::none()
                .fill(pal.bg_elevated)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .rounding(Rounding::same(12.0))
                .shadow(card_ui.visuals().popup_shadow)
                .inner_margin(Margin::same(20.0))
                .show(&mut card_ui, |ui| {
                    ui.set_width(width - 40.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);
                    ui.label(RichText::new(spec.title).font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
                    ui.label(RichText::new(spec.body).role(TextRole::Body).color(pal.text_secondary));
                    ui.add_space(4.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let confirm = if spec.danger {
                            danger_button(ui, pal, spec.confirm, spec.enabled)
                        } else {
                            primary_button(ui, pal, spec.confirm, spec.enabled)
                        };
                        if confirm.clicked() {
                            answer = Some(true);
                        }
                        if secondary_button(ui, pal, spec.cancel, true).clicked() {
                            answer = Some(false);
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
        answer = Some(false);
    }
    answer
}
