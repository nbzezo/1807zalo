//! Calendar math and text handling for the shared date-time picker (`controls::date_editor`).
//! Pure chrono code with no UI framework dependency, so the regression suite can check it directly.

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

/// Day word for property tiles and list rows: "Hôm nay", "Ngày mai", "Hôm qua", else
/// "T6, 19/12" (with the year when it is not this year's).
pub fn day_word(date: NaiveDate, today: NaiveDate) -> String {
    if date == today {
        return "Hôm nay".into();
    }
    if today.succ_opt() == Some(date) {
        return "Ngày mai".into();
    }
    if today.pred_opt() == Some(date) {
        return "Hôm qua".into();
    }
    let weekday = WEEKDAYS[date.weekday().num_days_from_monday() as usize];
    if date.year() == today.year() {
        format!("{weekday}, {}", date.format("%d/%m"))
    } else {
        format!("{weekday}, {}", date.format("%d/%m/%Y"))
    }
}

/// Length of a span in words: "45 phút", "1 giờ", "1 giờ 30 phút", "2 ngày".
pub fn span_text(minutes: i64) -> String {
    let minutes = minutes.max(0);
    if minutes < 60 {
        return format!("{minutes} phút");
    }
    if minutes < 24 * 60 {
        let (hours, rest) = (minutes / 60, minutes % 60);
        return if rest == 0 { format!("{hours} giờ") } else { format!("{hours} giờ {rest} phút") };
    }
    let days = minutes / (24 * 60);
    format!("{days} ngày")
}

/// What is left until `target`: "còn 2 giờ", "còn 3 ngày", "quá hạn 1 ngày". Spans of an hour
/// or more are rounded down to whole hours, a day or more to whole days.
pub fn time_left(target: NaiveDateTime, now: NaiveDateTime) -> String {
    let minutes = (target - now).num_minutes();
    let round = |minutes: i64| -> i64 {
        if minutes >= 24 * 60 {
            minutes - minutes % (24 * 60)
        } else if minutes >= 60 {
            minutes - minutes % 60
        } else {
            minutes
        }
    };
    if minutes >= 0 {
        format!("còn {}", span_text(round(minutes)))
    } else {
        format!("quá hạn {}", span_text(round(-minutes)))
    }
}

/// Deadline tile text: "Hôm nay 17:00 · còn 2 giờ".
pub fn deadline_text(target: NaiveDateTime, now: NaiveDateTime) -> String {
    format!("{} {} · {}", day_word(target.date(), now.date()), target.format("%H:%M"), time_left(target, now))
}

/// Appointment time pair: "T6, 19/12 · 09:30 → 10:30 · 1 giờ"; an end on another day keeps
/// its date ("→ T7, 20/12 10:30").
pub fn span_pair(start: NaiveDateTime, end: NaiveDateTime, today: NaiveDate) -> String {
    let end_text = if end.date() == start.date() {
        end.format("%H:%M").to_string()
    } else {
        format!("{} {}", day_word(end.date(), today), end.format("%H:%M"))
    };
    let length = span_text((end - start).num_minutes());
    format!("{} · {} → {end_text} · {length}", day_word(start.date(), today), start.format("%H:%M"))
}

/// What a date popover edits: the field it belongs to, the month on show and the time box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateDraft {
    /// The field as this draft last knew it.
    pub source: String,
    /// First day of the month on show.
    pub month: NaiveDate,
    /// The time box, which also takes "mai 9h".
    pub time: String,
}

impl DateDraft {
    /// The draft of a field with `text`.
    pub fn of(text: &str, today: NaiveDate) -> Self {
        let moment = parse_field(text);
        Self {
            source: text.to_owned(),
            month: month_start(moment.map_or(today, |moment| moment.date())),
            time: moment.map(|moment| moment.format("%H:%M").to_string()).unwrap_or_default(),
        }
    }

    pub fn moment(&self) -> Option<NaiveDateTime> {
        parse_field(&self.source)
    }

    pub fn day(&self) -> Option<NaiveDate> {
        self.moment().map(|moment| moment.date())
    }

    fn kept_time(&self) -> NaiveTime {
        self.moment().map_or_else(default_time, |moment| moment.time())
    }

    /// `date` at the time the field has.
    pub fn at_kept_time(&self, date: NaiveDate) -> NaiveDateTime {
        date.and_time(self.kept_time())
    }

    /// `date` at the time in the box, or at the time the field has when that is unreadable.
    pub fn at_typed_time(&self, date: NaiveDate) -> NaiveDateTime {
        date.and_time(parse_time(&self.time).unwrap_or_else(|| self.kept_time()))
    }

    /// Show the month after or before.
    pub fn turn_month(&mut self, forward: bool) {
        self.month = shift_month(self.month, if forward { 1 } else { -1 }).unwrap_or(self.month);
    }

    /// `moment` was picked; `None` empties the field. Gives back the new field.
    pub fn pick(&mut self, moment: Option<NaiveDateTime>) -> String {
        self.time = moment.map(|moment| moment.format("%H:%M").to_string()).unwrap_or_default();
        self.keep(moment)
    }

    fn keep(&mut self, moment: Option<NaiveDateTime>) -> String {
        if let Some(moment) = moment {
            self.month = month_start(moment.date());
        }
        self.source = moment.map(format_field).unwrap_or_default();
        self.source.clone()
    }

    /// The time box was changed to `text`. Gives back the new field when that means a moment.
    pub fn type_time(&mut self, text: String, today: NaiveDate) -> Option<String> {
        self.time = text;
        let moment = self.typed(today)?;
        Some(self.keep(Some(moment)))
    }

    /// The moment the time box means.
    fn typed(&self, today: NaiveDate) -> Option<NaiveDateTime> {
        if self.time.trim().is_empty() {
            return None;
        }
        if let Some(time) = parse_time(&self.time) {
            return Some(self.day().unwrap_or(today).and_time(time));
        }
        let parsed = super::task_quick_add::parse(&self.time, today, &[]);
        if parsed.title.is_empty() {
            parsed.due(today, self.kept_time())
        } else {
            None
        }
    }

    /// The line under the time box.
    pub fn time_hint(&self, today: NaiveDate) -> &'static str {
        if self.typed(today).is_none() && !self.time.trim().is_empty() {
            "Chưa hiểu. Gõ được: mai 9h, 20/12 17:00"
        } else {
            "Gõ được: mai 9h, 20/12 17:00"
        }
    }
}
