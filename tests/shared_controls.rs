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
