//! One-line task composer of the Tasks list: "Gọi khách mai 9h #khách !cao" becomes a task
//! titled "Gọi khách", due tomorrow at 09:00, labelled "khách", priority high. Pure chrono code
//! with no egui dependency, so the regression suite can check it directly.

use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime};

use crate::personal_tasks::TaskPriority;

/// What the composer understood from one line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickTask {
    /// The words left once dates, times, labels and priority were taken out.
    pub title: String,
    pub date: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub label_ids: Vec<i64>,
    pub priority: Option<TaskPriority>,
}

impl QuickTask {
    /// Deadline: the date (today when only a time was typed) at the time (`fallback` when
    /// only a date was typed). `None` when neither was typed.
    pub fn due(&self, today: NaiveDate, fallback: NaiveTime) -> Option<NaiveDateTime> {
        if self.date.is_none() && self.time.is_none() {
            return None;
        }
        Some(self.date.unwrap_or(today).and_time(self.time.unwrap_or(fallback)))
    }
}

/// Read one composer line. `labels` are the shared labels as (id, name); `#name` matches a
/// label case-insensitively, with `_` standing for a space. Tokens it does not understand stay
/// in the title, as does a capitalised "Mai" (a name, not "tomorrow"); bare "nay"/"kia" are
/// ordinary words, only "hôm nay" and "ngày kia" are dates. Only the first date,
/// time and priority count; repeats stay in the title.
pub fn parse(input: &str, today: NaiveDate, labels: &[(i64, &str)]) -> QuickTask {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    let mut task = QuickTask::default();
    let mut title: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let lower = token.to_lowercase();
        let next = tokens.get(index + 1).map(|next| next.to_lowercase());
        if task.date.is_none() {
            if let Some((date, used)) = date_phrase(token, &lower, next.as_deref(), today) {
                task.date = Some(date);
                index += used;
                continue;
            }
        }
        if task.time.is_none() {
            if let Some(time) = time_token(&lower) {
                task.time = Some(time);
                index += 1;
                continue;
            }
        }
        if let Some(name) = lower.strip_prefix('#') {
            let wanted = name.replace('_', " ");
            if let Some((id, _)) = labels.iter().find(|(_, label)| !wanted.is_empty() && label.to_lowercase() == wanted) {
                if !task.label_ids.contains(id) {
                    task.label_ids.push(*id);
                }
                index += 1;
                continue;
            }
        }
        if task.priority.is_none() {
            if let Some(priority) = lower.strip_prefix('!').and_then(priority_word) {
                task.priority = Some(priority);
                index += 1;
                continue;
            }
        }
        title.push(token);
        index += 1;
    }
    task.title = title.join(" ");
    task
}

/// A date starting at this token and how many tokens it used.
fn date_phrase(token: &str, lower: &str, next: Option<&str>, today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let days = |n: u64| today.checked_add_days(Days::new(n));
    match (lower, next) {
        ("hôm", Some("nay")) => return Some((today, 2)),
        ("ngày", Some("mai")) => return days(1).map(|date| (date, 2)),
        ("ngày", Some("kia")) => return days(2).map(|date| (date, 2)),
        ("thứ", Some(day)) => return weekday(day, today).map(|date| (date, 2)),
        _ => {}
    }
    if token == "mai" {
        return days(1).map(|date| (date, 1));
    }
    if let Some(day) = lower.strip_prefix('t').filter(|day| day.len() == 1) {
        if let Some(date) = weekday(day, today) {
            return Some((date, 1));
        }
    }
    if lower == "cn" {
        return weekday("cn", today).map(|date| (date, 1));
    }
    calendar_date(lower, today).map(|date| (date, 1))
}

/// Next "2".."7" or "cn" weekday strictly after today.
fn weekday(day: &str, today: NaiveDate) -> Option<NaiveDate> {
    let target = match day {
        "2" | "hai" => 0,
        "3" | "ba" => 1,
        "4" | "tư" => 2,
        "5" | "năm" => 3,
        "6" | "sáu" => 4,
        "7" | "bảy" => 5,
        "cn" => 6,
        _ => return None,
    };
    let current = today.weekday().num_days_from_monday();
    let ahead = (target + 7 - current) % 7;
    today.checked_add_days(Days::new(u64::from(if ahead == 0 { 7 } else { ahead })))
}

/// "20/12" (this year, or next year once it has passed) or "20/12/2027".
fn calendar_date(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let parts: Vec<&str> = text.split('/').collect();
    let number = |part: &str| (!part.is_empty() && part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.parse::<u32>().ok()).flatten();
    match parts.as_slice() {
        [day, month] => {
            let (day, month) = (number(day)?, number(month)?);
            let this_year = NaiveDate::from_ymd_opt(today.year(), month, day)?;
            if this_year >= today {
                Some(this_year)
            } else {
                NaiveDate::from_ymd_opt(today.year() + 1, month, day)
            }
        }
        [day, month, year] => {
            let year = i32::try_from(number(year)?).ok()?;
            let year = if year < 100 { 2000 + year } else { year };
            NaiveDate::from_ymd_opt(year, number(month)?, number(day)?)
        }
        _ => None,
    }
}

/// "9h", "9h30", "9g", "17:00". A bare number is not a time.
fn time_token(text: &str) -> Option<NaiveTime> {
    let (hours, minutes) = text.split_once([':', 'h', 'g'])?;
    let digits = |part: &str| part.len() <= 2 && part.bytes().all(|b| b.is_ascii_digit());
    if hours.is_empty() || !digits(hours) || !digits(minutes) {
        return None;
    }
    let minutes: u32 = if minutes.is_empty() { 0 } else { minutes.parse().ok()? };
    NaiveTime::from_hms_opt(hours.parse().ok()?, minutes, 0)
}

fn priority_word(word: &str) -> Option<TaskPriority> {
    match word {
        "khẩn" | "khan" | "gấp" | "gap" | "urgent" => Some(TaskPriority::Urgent),
        "cao" | "high" => Some(TaskPriority::High),
        "tb" | "vừa" | "vua" | "trungbình" | "trungbinh" | "medium" => Some(TaskPriority::Medium),
        "thấp" | "thap" | "low" => Some(TaskPriority::Low),
        _ => None,
    }
}
