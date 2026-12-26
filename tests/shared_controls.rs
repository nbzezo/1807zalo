//! Shared Tasks/Notes controls: the date picker's calendar math and text round-trip, plus the
//! source-level contract that keeps the controls on palette colors, text roles and a11y names.

use chrono::{Datelike, NaiveDate, NaiveTime, Weekday};
use zalo_rust::ui_core::date_pick;

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap_or_default()
}

fn time(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap_or_default()
}

#[test]
fn month_grid_is_six_monday_first_weeks_covering_the_month() {
    // December 2026 starts on a Tuesday and has 31 days.
    let grid = date_pick::month_grid(date(2026, 12, 18));
    assert_eq!(grid.len(), date_pick::GRID_DAYS);
    assert_eq!(grid[0], date(2026, 11, 30));
    assert_eq!(grid[0].weekday(), Weekday::Mon);
    assert!(grid.contains(&date(2026, 12, 1)) && grid.contains(&date(2026, 12, 31)));
    assert!(grid.windows(2).all(|pair| pair[0].succ_opt() == Some(pair[1])));
}

#[test]
fn month_starting_on_monday_has_no_leading_days() {
    // June 2026 starts on a Monday.
    let grid = date_pick::month_grid(date(2026, 6, 30));
    assert_eq!(grid[0], date(2026, 6, 1));
    assert_eq!(grid[41], date(2026, 7, 12));
}

#[test]
fn month_navigation_wraps_years_and_clamps_to_the_first() {
    assert_eq!(date_pick::shift_month(date(2026, 12, 31), 1), Some(date(2027, 1, 1)));
    assert_eq!(date_pick::shift_month(date(2026, 1, 31), -1), Some(date(2025, 12, 1)));
    assert_eq!(date_pick::shift_month(date(2026, 3, 15), 0), Some(date(2026, 3, 1)));
    assert_eq!(date_pick::shift_month(NaiveDate::MAX, 1), None);
    assert_eq!(date_pick::month_title(date(2026, 12, 1)), "Tháng 12, 2026");
}

#[test]
fn weekday_titles_start_on_monday() {
    assert_eq!(date_pick::WEEKDAYS, ["T2", "T3", "T4", "T5", "T6", "T7", "CN"]);
}

#[test]
fn quick_picks_name_today_tomorrow_and_the_next_monday() {
    // 2026-12-18 is a Friday.
    let picks = date_pick::quick_picks(date(2026, 12, 18));
    assert_eq!(
        picks,
        vec![
            ("Hôm nay", date(2026, 12, 18)),
            ("Ngày mai", date(2026, 12, 19)),
            ("Thứ 2 tới", date(2026, 12, 21)),
        ]
    );
    // On a Monday the next Monday is a week away, never today.
    let monday = date_pick::quick_picks(date(2026, 12, 21));
    assert_eq!(monday[2], ("Thứ 2 tới", date(2026, 12, 28)));
}

#[test]
fn typed_times_accept_common_vietnamese_forms() {
    assert_eq!(date_pick::parse_time("17:00"), Some(time(17, 0)));
    assert_eq!(date_pick::parse_time(" 9h30 "), Some(time(9, 30)));
    assert_eq!(date_pick::parse_time("9H"), Some(time(9, 0)));
    assert_eq!(date_pick::parse_time("8"), Some(time(8, 0)));
    assert_eq!(date_pick::parse_time("7:5"), Some(time(7, 5)));
    for bad in ["", "24:00", "12:60", "mai", "9h3x", "-1"] {
        assert_eq!(date_pick::parse_time(bad), None, "{bad}");
    }
}

#[test]
fn field_text_round_trips_in_the_task_editor_format() {
    let moment = date(2026, 12, 20).and_time(time(17, 0));
    let text = date_pick::format_field(moment);
    assert_eq!(text, "20/12/2026 17:00");
    assert_eq!(date_pick::parse_field(&text), Some(moment));
    assert_eq!(date_pick::FIELD_FORMAT, "%d/%m/%Y %H:%M");
    // The editor parses the same text, so a picked date always saves.
    assert!(zalo_rust::task_editor::parse_time(&text, &chrono::Utc).is_ok_and(|ms| ms.is_some()));
    assert_eq!(
        date_pick::parse_field("20/12/2026"),
        Some(date(2026, 12, 20).and_time(NaiveTime::MIN))
    );
    assert_eq!(date_pick::parse_field("2026-12-20"), None);
}

#[test]
fn picking_a_day_keeps_the_typed_time_or_falls_back() {
    let day = date(2026, 12, 21);
    assert_eq!(date_pick::compose(day, "14:30", time(9, 0)), "21/12/2026 14:30");
    assert_eq!(date_pick::compose(day, "", time(9, 0)), "21/12/2026 09:00");
    assert_eq!(date_pick::compose(day, "sai", time(9, 0)), "21/12/2026 09:00");
    assert_eq!(date_pick::initial_time("20/12/2026 17:45"), time(17, 45));
    assert_eq!(date_pick::initial_time(""), date_pick::default_time());
    assert_eq!(date_pick::default_time(), time(9, 0));
}

#[test]
fn controls_follow_the_design_system() {
    let source = include_str!("../src/gui/controls.rs").replace("\r\n", "\n");
    // Palette and text roles only (R13/R14 cover the rest of src/gui).
    assert!(!source.contains("from_rgb"));
    assert!(!source.contains("FontId::proportional"));
    // Radius ladder: 6 (icon/segment), 8 (button/track), 11 (chip), 12 (dialog), plus pills
    // (day cell, progress track).
    for radius in ["CornerRadius::same(6)", "CornerRadius::same(8)", "CornerRadius::same(11)"] {
        assert!(source.contains(radius), "{radius}");
    }
    for call in ["CornerRadius::same(", "CornerRadius::from("] {
        for rounding in source.match_indices(call).map(|(at, _)| &source[at..]) {
            let value = rounding[call.len()..].split(')').next().unwrap_or_default();
            assert!(
                ["6", "8", "11", "12", "COMPACT_HEIGHT * 0.5", "PROGRESS_HEIGHT * 0.5", "rounding", "PANE_ROUNDING"].contains(&value),
                "radius off the ladder: {value}"
            );
        }
    }
    // Icon-only buttons are named for screen readers; custom widgets report their role.
    assert!(source.contains(".on_hover_text_named(tooltip)"));
    assert!(source.matches("widget_info(").count() >= 4);
    // Accent text on tinted surfaces uses primary_text, white text only on the accent fill.
    assert!(source.contains("pal.primary_text"));
    assert!(source.contains("pal.primary_fg"));
}

#[test]
fn task_editor_uses_the_shared_controls_and_keeps_escape_order() {
    let editor = include_str!("../src/gui/personal_task_editor.rs").replace("\r\n", "\n");
    for call in [
        "controls::primary_button_hint(ui, pal, label, \"Ctrl+S\"",
        "controls::secondary_button(ui, pal, \"Hủy\", true)",
        "controls::segmented(ui, pal, &mut editor.task.content.kind",
        "controls::segmented(ui, pal, &mut content.repeat",
        "controls::date_editor(ui, pal, \"task_due\", &mut editor.due",
        "controls::date_editor(ui, pal, \"task_start\", &mut editor.start",
    ] {
        assert!(editor.contains(call), "{call}");
    }
    // Property tiles report their open popovers, so Escape closes one before the editor.
    assert!(editor.contains("menu_open |= self.task_properties(ui, pal, &mut editor, files_enabled, &mut requests, !wide);"));
    assert!(editor.contains("menu_open |= self.task_adds_column(ui, pal, &mut editor, files_enabled, &mut requests);"));
    assert!(!editor.contains("DD/MM/YYYY HH:MM (bắt buộc)"));
}

#[test]
fn tasks_page_uses_the_redesigned_layout() {
    let tasks = include_str!("../src/gui/personal_tasks.rs").replace("\r\n", "\n");
    for call in [
        "controls::segmented(ui, pal, &mut self.tasks_ui.data.view.page_view, &PageView::ALL)",
        "controls::chip_menu(ui, pal, &format!(\"Nhóm: {group_name}\")",
        "controls::chip_menu(ui, pal, &format!(\"Sắp xếp: {sort_name}\")",
        "response.context_menu(|ui| row_menu(",
        "fn task_bulk_bar(",
        "fn tasks_board(",
        "controls::split_button(ui, pal, \"Tạo\"",
        "controls::search_field(",
        "controls::chip_menu(ui, pal, \"Bộ lọc\"",
        "filter_heading(ui, pal, \"Trạng thái\")",
        "filter_heading(ui, pal, \"Ưu tiên\")",
        "filter_heading(ui, pal, \"Nhãn\")",
        "filter_heading(ui, pal, \"Hội thoại\")",
        "controls::notice(ui, pal, controls::Tone::Danger, &self.tasks_ui.data.error",
        "controls::round_check(",
        "fn calendar_grid(",
        "fn agenda(",
        "QuickView::Overdue",
    ] {
        assert!(tasks.contains(call), "{call}");
    }
    // Rows and cells are whole-surface click targets with children on top, not bare buttons.
    assert!(tasks.contains("Sense::click_and_drag() } else { Sense::click() };"));
    assert!(tasks.contains("egui::UiBuilder::new().sense(sense)"));
    assert!(!tasks.contains("ui.group("));
    assert!(!tasks.contains("ui.columns("));
    let editor = include_str!("../src/gui/personal_task_editor.rs");
    assert!(editor.contains("controls::detail_pane(root, pal, pane_id, &spec,"));
    assert!(editor.contains("kind: \"task\""));
    assert!(!editor.contains("egui::Window::new("));
    // The detail window floats; its title bar pins, minimizes, maximizes and closes it.
    let controls = include_str!("../src/gui/controls.rs");
    for marker in ["egui::Window::new(spec.title)", "egui::Panel::right(", "\"Ghim thành cột bên phải\"", "\"Thu nhỏ\"", "\"Phóng to\"", "\"Mở lại cửa sổ\""] {
        assert!(controls.contains(marker), "{marker}");
    }
    // The pane is drawn before the list's CentralPanel so a pinned column takes its width first,
    // and the list stays usable beside a floating window.
    let page = tasks.split("pub(super) fn render_personal_tasks(").nth(1).unwrap_or_default();
    let pane = page.find("self.render_task_editor(root, pal);");
    let central = page.find("egui::CentralPanel::default()");
    assert!(pane.is_some_and(|pane| central.is_some_and(|central| pane < central)));
    assert!(page.contains("self.tasks_ui.data.detail.editor.is_none() || !controls::pane_modal(ctx)"));
    assert!(page.contains("!self.guard_task_editor(false)"));
}

#[test]
fn notes_board_uses_cards_quick_capture_and_a_detail_pane() {
    let notes = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    let board = notes
        .split("pub(super) fn render_personal_notes(")
        .nth(1)
        .and_then(|rest| rest.split("fn handle_note_file_input(").next())
        .unwrap_or_default();
    for call in [
        "controls::segmented(ui, pal, &mut view",
        "controls::search_field(",
        "controls::split_button(ui, pal, \"Ghi chú mới\"",
        "controls::filter_chip(ui, pal, narrow.labels.is_empty(), \"Mọi nhãn\"",
        "quick_capture(ui, pal)",
        "NoteCard {",
        ".step_by(columns)",
        "controls::notice(ui, pal, controls::Tone::Danger, &self.notes_ui.data.board.error",
    ] {
        assert!(board.contains(call), "{call}");
    }
    assert!(!board.contains("\"Màu: {}\""), "color shows as the card tint, not as text");
    let pane = board.find("self.render_note_editor(root, pal);");
    let central = board.find("egui::CentralPanel::default()");
    assert!(pane.is_some_and(|pane| central.is_some_and(|central| pane < central)));
    assert!(board.contains("!self.notes_ui.data.editor.open || !controls::pane_modal(ctx)"));
    // New notes open in the detail window instead of an inline capture box.
    assert!(!notes.contains("fn note_capture("));
    assert!(board.contains("if self.edit_personal_note(ctx, note) {"));
    let editor = notes.split("fn render_note_editor(").nth(1).unwrap_or_default();
    assert!(editor.contains("controls::detail_pane(root, pal, Id::unique((\"note_editor\", &account, nonce)), &spec,"));
    assert!(editor.contains("controls::confirm_dialog("));
    assert!(editor.contains("note_color_swatches(ui, pal, &mut draft.note.color)"));
    assert!(!editor.contains("egui::ComboBox"));
    // Errors in the editor read as errors, not as body text.
    assert!(editor.contains("controls::notice(ui, pal, controls::Tone::Danger, error, None)"));
}

#[test]
fn notices_stay_one_row_high_and_the_draft_notice_waits_for_the_editor_to_close() {
    let controls = include_str!("../src/gui/controls.rs").replace("\r\n", "\n");
    let notice = controls
        .split("pub(super) fn notice(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .unwrap_or_default();
    // A bare centered `with_layout` fills the page and hides the board below the notice.
    assert!(notice.contains("Vec2::new(ui.available_width(), CONTROL_HEIGHT)"));
    assert!(notice.contains("ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center)"));
    assert!(!notice.contains("ui.with_layout(egui::Layout::right_to_left"));

    let notes = include_str!("../src/gui/personal_notes.rs").replace("\r\n", "\n");
    let before = notes.split("\"Bạn có một bản nháp chưa lưu.\"").next().unwrap_or_default();
    let condition = before.rsplit("if ").next().unwrap_or_default();
    assert!(condition.starts_with("!self.notes_ui.data.editor.open"));
}

/// Content wider than a right-hand panel is cut inside it. It must not move the panel's left
/// edge, or the central area paints over the start of every row.
#[test]
fn wide_content_does_not_shrink_a_right_panel() {
    use eframe::egui;
    let ctx = egui::Context::default();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 600.0))),
        ..Default::default()
    };
    let mut central = egui::Rect::NOTHING;
    for _ in 0..3 {
        let mut output = ctx.run_ui(input(), |root| {
            egui::Panel::right("panel").exact_size(340.0).show_separator_line(false).show(root, |ui| {
                zalo_rust::gui::responsive::fixed_panel_body(ui, |ui| {
                    ui.allocate_exact_size(egui::vec2(380.0, 6.0), egui::Sense::hover());
                })
            });
            egui::CentralPanel::no_frame().show(root, |ui| central = ui.max_rect());
        });
        output.textures_delta.clear();
    }
    assert_eq!(central.right(), 660.0);
}

#[test]
fn a_date_draft_keeps_the_time_and_reads_what_is_typed() {
    use chrono::{Datelike, NaiveDate};
    use zalo_rust::ui_core::date_pick::{format_field, DateDraft};
    let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
    let today = day(26);
    let text = |date: NaiveDate, hour, minute| format_field(date.and_hms_opt(hour, minute, 0).unwrap());
    let mut draft = DateDraft::of(&text(day(20), 9, 30), today);
    assert_eq!((draft.day(), draft.time.as_str()), (Some(day(20)), "09:30"));
    let picked = draft.at_kept_time(day(22));
    assert_eq!(draft.pick(Some(picked)), text(day(22), 9, 30), "another day keeps the time");
    assert_eq!(draft.type_time("14:15".into(), today), Some(text(day(22), 14, 15)));
    assert_eq!(draft.type_time("mai 8h".into(), today), Some(text(day(27), 8, 0)));
    assert_eq!(draft.type_time("mai họp".into(), today), None, "words that are no time");
    assert_eq!(draft.day(), Some(day(27)), "the value stays while the box is unreadable");
    draft.turn_month(true);
    assert_eq!((draft.month.year(), draft.month.month()), (2027, 1));
    assert_eq!(draft.pick(None), "");
    assert!(draft.time.is_empty() && draft.day().is_none());
}
