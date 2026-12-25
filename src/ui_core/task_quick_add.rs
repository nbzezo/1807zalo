//! One-line task composer of the Tasks list: "Gọi khách mai 9h #khách !cao" becomes a task
//! titled "Gọi khách", due tomorrow at 09:00, labelled "khách", priority high. Pure chrono code
//! with no UI framework dependency, so the regression suite can check it directly.
//!
//! Vietnamese date and time phrases it reads (first match wins, the rest stays in the title):
//! - day words: "hôm nay", "mai", "ngày mai", "ngày kia", "mốt", "ngày mốt";
//! - weekdays: "t2".."t7", "cn", "thứ 2".."thứ 7", "thứ hai".."thứ bảy", "chủ nhật", each
//!   optionally followed by "tuần sau" / "tuần tới" (that weekday of next week);
//! - dates: "20/12", "20/12/2027";
//! - relative: "30 phút nữa", "2 tiếng nữa", "3 ngày nữa", "sau 2 tuần";
//! - times: "9h", "9h30", "9:30", "9g", "9 giờ", "9 giờ 30", with an optional leading "lúc";
//! - part of day next to a time or a day word: "chiều 3h", "3h chiều", "tối nay", "sáng mai".
//!
//! Typed without diacritics the same phrases count, but words that read as something else
//! without accents ("mot", "thu", "toi", "nua", "gio"…) only count when the whole line is
//! typed without accents, so "Gọi một lần" never becomes a date.

use chrono::{Datelike, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};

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

    /// Like [`QuickTask::due`], but a time typed without a day that has already passed `now`
    /// means tomorrow ("8h" typed at 10:00 is tomorrow morning, not two hours late).
    pub fn due_at(&self, now: NaiveDateTime, fallback: NaiveTime) -> Option<NaiveDateTime> {
        let today = now.date();
        match (self.date, self.time) {
            (None, Some(time)) if time <= now.time() => today.succ_opt().map(|day| day.and_time(time)),
            _ => self.due(today, fallback),
        }
    }

    /// The line said something about when.
    pub fn has_when(&self) -> bool {
        self.date.is_some() || self.time.is_some()
    }
}

/// Read one composer line on `today` (relative times count from midnight). Kept for callers
/// without a clock; the composer itself uses [`parse_at`].
pub fn parse(input: &str, today: NaiveDate, labels: &[(i64, &str)]) -> QuickTask {
    parse_at(input, today.and_time(NaiveTime::MIN), labels, true)
}

/// Read one composer line at `now`. `labels` are the shared labels as (id, name); `#name`
/// matches a label case-insensitively, with `_` standing for a space. Tokens it does not
/// understand stay in the title, as does a capitalised "Mai" (a name, not "tomorrow"); bare
/// "nay"/"kia" are ordinary words. Only the first date, time and priority count; repeats stay
/// in the title. `read_when: false` ("Không phải ngày giờ") keeps every date and time word in
/// the title.
pub fn parse_at(input: &str, now: NaiveDateTime, labels: &[(i64, &str)], read_when: bool) -> QuickTask {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    let lower: Vec<String> = tokens.iter().map(|token| token.to_lowercase()).collect();
    let words = Words { lower: &lower, plain: input.is_ascii() };
    let today = now.date();
    let mut task = QuickTask::default();
    let mut part: Option<DayPart> = None;
    let mut title: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let current = lower[index].as_str();
        if read_when {
            if task.date.is_none() && task.time.is_none() {
                if let Some((moment, used)) = relative(&words, index, now) {
                    task.date = Some(moment.date);
                    task.time = moment.time;
                    index += used;
                    continue;
                }
            }
            if task.date.is_none() {
                if let Some((date, used)) = date_phrase(&words, token, index, today) {
                    task.date = Some(date);
                    index += used;
                    continue;
                }
            }
            if task.time.is_none() {
                let lead = usize::from(words.is(index, "lúc", "luc"));
                if let Some((time, used)) = time_phrase(&words, index + lead) {
                    task.time = Some(time);
                    index += lead + used;
                    if let Some(after) = day_part(&words, index) {
                        part = part.or(Some(after));
                        index += 1;
                    }
                    continue;
                }
            }
            if part.is_none() {
                if let Some(found) = day_part(&words, index) {
                    let next_is_time = task.time.is_none()
                        && (time_phrase(&words, index + 1).is_some()
                            || (words.is(index + 1, "lúc", "luc") && time_phrase(&words, index + 2).is_some()));
                    let day = if task.date.is_none() { day_after_part(&words, index + 1, today) } else { None };
                    if next_is_time {
                        part = Some(found);
                        index += 1;
                        continue;
                    }
                    if let Some((date, used)) = day {
                        part = Some(found);
                        task.date = Some(date);
                        index += 1 + used;
                        continue;
                    }
                    if task.date.is_some() && task.time.is_none() {
                        part = Some(found);
                        index += 1;
                        continue;
                    }
                }
            }
        }
        if let Some(name) = current.strip_prefix('#') {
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
            if let Some(priority) = current.strip_prefix('!').and_then(priority_word) {
                task.priority = Some(priority);
                index += 1;
                continue;
            }
        }
        title.push(token);
        index += 1;
    }
    if let Some(part) = part {
        task.time = Some(match task.time {
            Some(time) => part.adjust(time),
            None => part.default_time(),
        });
    }
    task.title = title.join(" ");
    task
}

/// Lower-cased tokens of one line and whether the line has no diacritics at all.
struct Words<'a> {
    lower: &'a [String],
    plain: bool,
}

impl Words<'_> {
    fn get(&self, index: usize) -> Option<&str> {
        self.lower.get(index).map(String::as_str)
    }

    /// Token `index` is `accented`, or `bare` (its unaccented spelling) on a line typed
    /// without accents.
    fn is(&self, index: usize, accented: &str, bare: &str) -> bool {
        self.get(index).is_some_and(|word| word == accented || (self.plain && word == bare))
    }

    fn number(&self, index: usize) -> Option<u32> {
        let word = self.get(index)?;
        (!word.is_empty() && word.len() <= 3 && word.bytes().all(|b| b.is_ascii_digit()))
            .then(|| word.parse().ok())
            .flatten()
    }
}

struct Moment {
    date: NaiveDate,
    time: Option<NaiveTime>,
}

/// "30 phút nữa", "2 tiếng nữa", "3 ngày nữa", "1 tuần nữa", "sau 2 tiếng".
fn relative(words: &Words, index: usize, now: NaiveDateTime) -> Option<(Moment, usize)> {
    let (count, unit_at, used) = if words.is(index, "sau", "sau") {
        (words.number(index + 1)?, index + 2, 3)
    } else {
        let count = words.number(index)?;
        if !words.is(index + 2, "nữa", "nua") {
            return None;
        }
        (count, index + 1, 3)
    };
    if count == 0 {
        return None;
    }
    let count = i64::from(count);
    let minutes = if words.is(unit_at, "phút", "phut") {
        Some(count)
    } else if words.is(unit_at, "tiếng", "tieng") || words.is(unit_at, "giờ", "gio") {
        Some(count * 60)
    } else {
        None
    };
    if let Some(minutes) = minutes {
        let at = now.checked_add_signed(Duration::minutes(minutes))?;
        let at = at.date().and_hms_opt(at.hour(), at.minute(), 0)?;
        return Some((Moment { date: at.date(), time: Some(at.time()) }, used));
    }
    let days = if words.is(unit_at, "ngày", "ngay") {
        count
    } else if words.is(unit_at, "tuần", "tuan") {
        count * 7
    } else {
        return None;
    };
    let date = now.date().checked_add_days(Days::new(u64::try_from(days).ok()?))?;
    Some((Moment { date, time: None }, used))
}

/// A date starting at token `index` and how many tokens it used.
fn date_phrase(words: &Words, token: &str, index: usize, today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let days = |n: u64| today.checked_add_days(Days::new(n));
    if words.is(index, "hôm", "hom") && words.is(index + 1, "nay", "nay") {
        return Some((today, 2));
    }
    if words.is(index, "ngày", "ngay") {
        if words.is(index + 1, "mai", "mai") {
            return days(1).map(|date| (date, 2));
        }
        if words.is(index + 1, "kia", "kia") || words.is(index + 1, "mốt", "mot") {
            return days(2).map(|date| (date, 2));
        }
    }
    if token == "mai" {
        return days(1).map(|date| (date, 1));
    }
    if words.get(index) == Some("mốt") {
        return days(2).map(|date| (date, 1));
    }
    let Some((target, used)) = weekday_phrase(words, index) else {
        return calendar_date(token, today).map(|date| (date, 1));
    };
    let next_week = (words.is(index + used, "tuần", "tuan"))
        && (words.is(index + used + 1, "sau", "sau") || words.is(index + used + 1, "tới", "toi"));
    if next_week {
        let monday = today.checked_sub_days(Days::new(u64::from(today.weekday().num_days_from_monday())))?;
        return monday.checked_add_days(Days::new(7 + u64::from(target))).map(|date| (date, used + 2));
    }
    let current = today.weekday().num_days_from_monday();
    let ahead = (target + 7 - current) % 7;
    today
        .checked_add_days(Days::new(u64::from(if ahead == 0 { 7 } else { ahead })))
        .map(|date| (date, used))
}

/// Weekday (0 = Monday) named at `index` and the tokens it used.
fn weekday_phrase(words: &Words, index: usize) -> Option<(u32, usize)> {
    let word = words.get(index)?;
    if words.is(index, "thứ", "thu") {
        if let Some(day) = words.get(index + 1).and_then(weekday_word) {
            return Some((day, 2));
        }
    }
    if words.is(index, "chủ", "chu") && words.is(index + 1, "nhật", "nhat") {
        return Some((6, 2));
    }
    if word == "cn" {
        return Some((6, 1));
    }
    if let Some(day) = word.strip_prefix('t').filter(|day| day.len() == 1).and_then(weekday_word) {
        return Some((day, 1));
    }
    None
}

fn weekday_word(day: &str) -> Option<u32> {
    Some(match day {
        "2" | "hai" => 0,
        "3" | "ba" => 1,
        "4" | "tư" | "tu" => 2,
        "5" | "năm" | "nam" => 3,
        "6" | "sáu" | "sau" => 4,
        "7" | "bảy" | "bay" => 5,
        _ => return None,
    })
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

/// A time starting at token `index`: "9h", "9h30", "9g", "17:00", or "9 giờ" / "9 giờ 30"
/// (an optional "phút" after the minutes). A bare number is not a time.
fn time_phrase(words: &Words, index: usize) -> Option<(NaiveTime, usize)> {
    let word = words.get(index)?;
    if let Some(time) = time_token(word) {
        return Some((time, 1));
    }
    let hours = words.number(index)?;
    if !words.is(index + 1, "giờ", "gio") || words.is(index + 2, "nữa", "nua") {
        return None;
    }
    if let Some(minutes) = words.number(index + 2).filter(|minutes| *minutes < 60) {
        let used = if words.is(index + 3, "phút", "phut") { 4 } else { 3 };
        return NaiveTime::from_hms_opt(hours, minutes, 0).map(|time| (time, used));
    }
    NaiveTime::from_hms_opt(hours, 0, 0).map(|time| (time, 2))
}

/// "9h", "9h30", "9g", "17:00".
fn time_token(text: &str) -> Option<NaiveTime> {
    let (hours, minutes) = text.split_once([':', 'h', 'g'])?;
    let digits = |part: &str| part.len() <= 2 && part.bytes().all(|b| b.is_ascii_digit());
    if hours.is_empty() || !digits(hours) || !digits(minutes) {
        return None;
    }
    let minutes: u32 = if minutes.is_empty() { 0 } else { minutes.parse().ok()? };
    NaiveTime::from_hms_opt(hours.parse().ok()?, minutes, 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DayPart {
    Morning,
    Noon,
    Afternoon,
    Evening,
    Night,
}

impl DayPart {
    /// "chiều 3h" is 15:00, "trưa 1h" 13:00, "sáng 9h" stays 09:00.
    fn adjust(self, time: NaiveTime) -> NaiveTime {
        let hour = time.hour();
        let later = match self {
            DayPart::Morning => false,
            DayPart::Noon => hour < 11,
            DayPart::Afternoon | DayPart::Evening => hour < 12,
            DayPart::Night => (6..12).contains(&hour),
        };
        if later {
            NaiveTime::from_hms_opt(hour + 12, time.minute(), 0).unwrap_or(time)
        } else {
            time
        }
    }

    /// Time of "sáng mai", "tối nay" without a clock time.
    fn default_time(self) -> NaiveTime {
        let hour = match self {
            DayPart::Morning => 9,
            DayPart::Noon => 12,
            DayPart::Afternoon => 14,
            DayPart::Evening => 20,
            DayPart::Night => 22,
        };
        NaiveTime::from_hms_opt(hour, 0, 0).unwrap_or(NaiveTime::MIN)
    }
}

fn day_part(words: &Words, index: usize) -> Option<DayPart> {
    [
        ("sáng", "sang", DayPart::Morning),
        ("trưa", "trua", DayPart::Noon),
        ("chiều", "chieu", DayPart::Afternoon),
        ("tối", "toi", DayPart::Evening),
        ("đêm", "dem", DayPart::Night),
    ]
    .into_iter()
    .find(|(accented, bare, _)| words.is(index, accented, bare))
    .map(|(_, _, part)| part)
}

/// Day word right after a part of day: "tối nay", "sáng mai", "chiều thứ 6", "sáng 20/12".
fn day_after_part(words: &Words, index: usize, today: NaiveDate) -> Option<(NaiveDate, usize)> {
    if words.is(index, "nay", "nay") {
        return Some((today, 1));
    }
    date_phrase(words, words.get(index)?, index, today)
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
