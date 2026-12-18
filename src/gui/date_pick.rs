//! Calendar math and text handling for the shared date-time picker (`controls::date_time_field`).
//! Pure chrono code with no egui dependency, so the regression suite can check it directly.

use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

/// Text format of a date-time field; the same one `task_editor::parse_time` reads.
pub const FIELD_FORMAT: &str = "%d/%m/%Y %H:%M";
/// Weekday column titles, Monday first.
pub const WEEKDAYS: [&str; 7] = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
/// The month grid always shows six full weeks so the popup keeps one height.
pub const GRID_DAYS: usize = 42;

/// First day of `date`'s month.
pub fn month_start(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap_or(date)
}

/// First day of the month `delta` months away, or `None` outside chrono's range.
pub fn shift_month(month: NaiveDate, delta: i32) -> Option<NaiveDate> {
    let start = month_start(month);
    let step = Months::new(delta.unsigned_abs());
    if delta >= 0 {
        start.checked_add_months(step)
    } else {
        start.checked_sub_months(step)
    }
}

/// Six Monday-first weeks covering `month`, starting on the Monday on or before its first day.
/// Shorter only at the very end of chrono's range.
pub fn month_grid(month: NaiveDate) -> Vec<NaiveDate> {
    let start = month_start(month);
    let lead = u64::from(start.weekday().num_days_from_monday());
    let Some(first) = start.checked_sub_days(Days::new(lead)) else {
        return Vec::new();
    };
    first.iter_days().take(GRID_DAYS).collect()
}

/// Popup title for a month, such as "Tháng 12, 2026".
pub fn month_title(month: NaiveDate) -> String {
    format!("Tháng {}, {}", month.month(), month.year())
}

/// One-click choices above the grid: today, tomorrow and the next Monday after today.
pub fn quick_picks(today: NaiveDate) -> Vec<(&'static str, NaiveDate)> {
    let mut picks = vec![("Hôm nay", today)];
    if let Some(tomorrow) = today.succ_opt() {
        picks.push(("Ngày mai", tomorrow));
    }
    let ahead = 7 - u64::from(today.weekday().num_days_from_monday());
    if let Some(monday) = today.checked_add_days(Days::new(ahead)) {
        debug_assert_eq!(monday.weekday(), Weekday::Mon);
        picks.push(("Thứ 2 tới", monday));
    }
    picks
}

/// Read a time typed as "17:00", "9:5", "9h", "9h30" or "17" (hours only).
pub fn parse_time(input: &str) -> Option<NaiveTime> {
    let text = input.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    let (hours, minutes) = match text.split_once([':', 'h']) {
        Some((h, m)) => (h.trim(), m.trim()),
        None => (text.as_str(), ""),
    };
    let hours: u32 = hours.parse().ok()?;
    let minutes: u32 = if minutes.is_empty() { 0 } else { minutes.parse().ok()? };
    NaiveTime::from_hms_opt(hours, minutes, 0)
}

/// Read a field written as `FIELD_FORMAT`, or as a date alone ("20/12/2026", meaning 00:00).
pub fn parse_field(input: &str) -> Option<NaiveDateTime> {
    let text = input.trim();
    NaiveDateTime::parse_from_str(text, FIELD_FORMAT).ok().or_else(|| {
        NaiveDate::parse_from_str(text, "%d/%m/%Y")
            .ok()
            .map(|date| date.and_time(NaiveTime::MIN))
    })
}

/// Field text for a picked moment.
pub fn format_field(moment: NaiveDateTime) -> String {
    moment.format(FIELD_FORMAT).to_string()
}

/// Field text for `date` at the time typed in the popup, or at `fallback` when that is empty or
/// unreadable, so picking a day never loses the date because of a half-typed time.
pub fn compose(date: NaiveDate, time_text: &str, fallback: NaiveTime) -> String {
    format_field(date.and_time(parse_time(time_text).unwrap_or(fallback)))
}

/// Time shown in the popup when it opens: the field's own time, else 09:00.
pub fn initial_time(field: &str) -> NaiveTime {
    parse_field(field)
        .map(|moment| moment.time())
        .unwrap_or_else(default_time)
}

/// Time used when a day is picked without a readable time.
pub fn default_time() -> NaiveTime {
    NaiveTime::from_hms_opt(9, 0, 0).unwrap_or(NaiveTime::MIN)
}
