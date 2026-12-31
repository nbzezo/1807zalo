//! What the windows behind the "+" of the message box hold: a poll, a reminder for everyone, the
//! people whose cards are sent and a bank account. Here is what makes them ready to be sent.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};

use crate::bank_card::BANKS;
use crate::contact_card::SharedPerson;
use crate::group_invite::Candidate;
use crate::poll::{NewPoll, LEAST_OPTIONS, MOST_OPTIONS};
use crate::shared_reminder::{ReminderDraft, Repeat, SharedReminder};
use crate::text_norm::nfc;
use crate::ui_core::date_pick::{format_field, parse_field, WEEKDAYS};
use crate::ui_core::task_words::WEEKDAY_NAMES;
use crate::vn_search::fold_vn_search;

/// Told in a group where members may not make polls.
pub const POLLS_LOCKED: &str = "Nhóm này chỉ cho trưởng nhóm và phó nhóm tạo";

/// `moment` on the clock of this machine, in milliseconds since the epoch.
pub fn to_ms(moment: NaiveDateTime) -> Option<i64> {
    use chrono::TimeZone;
    chrono::Local.from_local_datetime(&moment).earliest().map(|at| at.timestamp_millis())
}

/// When a poll ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PollEnd {
    #[default]
    Never,
    OneDay,
    ThreeDays,
    /// At the moment in [`PollDraft::at`].
    Picked,
}

impl PollEnd {
    pub const ALL: [Self; 4] = [Self::Never, Self::OneDay, Self::ThreeDays, Self::Picked];

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "Không giới hạn",
            Self::OneDay => "Sau 1 ngày",
            Self::ThreeDays => "Sau 3 ngày",
            Self::Picked => "Chọn ngày giờ…",
        }
    }
}

/// A poll as it is being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollDraft {
    pub question: String,
    /// Rows of the window; an empty one is left out.
    pub options: Vec<String>,
    pub end: PollEnd,
    /// Text of the date field.
    pub at: String,
    pub allow_many: bool,
    pub allow_adding: bool,
    pub hide_results: bool,
    pub hide_names: bool,
}

impl Default for PollDraft {
    fn default() -> Self {
        Self {
            question: String::new(),
            options: vec![String::new(); LEAST_OPTIONS],
            end: PollEnd::Never,
            at: String::new(),
            allow_many: true,
            allow_adding: false,
            hide_results: false,
            hide_names: false,
        }
    }
}

impl PollDraft {
    fn written(&self) -> Vec<String> {
        self.options.iter().map(|option| nfc(option.trim()).into_owned()).filter(|option| !option.is_empty()).collect()
    }

    /// Whether there is something to vote on.
    pub fn is_ready(&self) -> bool {
        !self.question.trim().is_empty() && self.written().len() >= LEAST_OPTIONS
    }

    pub fn takes_more(&self) -> bool {
        self.options.len() < MOST_OPTIONS
    }

    /// The poll to make at `now`, or what is wrong with it.
    pub fn poll(&self, now: NaiveDateTime) -> Result<NewPoll, &'static str> {
        let options = self.written();
        if self.question.trim().is_empty() {
            return Err("Chưa có câu hỏi.");
        }
        if options.len() < LEAST_OPTIONS {
            return Err("Cần ít nhất 2 phương án.");
        }
        let mut seen: Vec<String> = options.iter().map(|option| option.to_lowercase()).collect();
        seen.sort_unstable();
        if seen.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("Có hai phương án giống nhau.");
        }
        let end = match self.end {
            PollEnd::Never => None,
            PollEnd::OneDay => Some(now + Duration::days(1)),
            PollEnd::ThreeDays => Some(now + Duration::days(3)),
            PollEnd::Picked => {
                let end = parse_field(&self.at).ok_or("Chọn ngày giờ kết thúc.")?;
                if end <= now {
                    return Err("Giờ kết thúc phải sau lúc này.");
                }
                Some(end)
            }
        };
        let expired_time = match end {
            None => 0,
            Some(end) => to_ms(end).ok_or("Chọn ngày giờ kết thúc khác.")?,
        };
        Ok(NewPoll {
            question: nfc(self.question.trim()).into_owned(),
            options,
            expired_time,
            allow_multi_choices: self.allow_many,
            allow_add_new_option: self.allow_adding,
            is_hide_vote_preview: self.hide_results,
            is_anonymous: self.hide_names,
        })
    }
}

/// A reminder for everyone as it is being written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReminderForm {
    /// Number of the reminder that is changed.
    pub id: Option<String>,
    pub title: String,
    /// Text of the date field.
    pub at: String,
    pub repeat: Repeat,
}

impl ReminderForm {
    /// The form to change `reminder`, at its next time after `now_ms`.
    pub fn of(reminder: &SharedReminder, now_ms: i64) -> Self {
        let next = crate::clock::local_datetime(reminder.next_ms(now_ms)).map(|at| at.naive_local());
        Self {
            id: Some(reminder.id.clone()),
            title: reminder.title.clone(),
            at: next.map(format_field).unwrap_or_default(),
            repeat: reminder.repeat,
        }
    }

    pub fn is_ready(&self) -> bool {
        !self.title.trim().is_empty() && parse_field(&self.at).is_some()
    }

    /// What to ask of Zalo, or what is wrong.
    pub fn draft(&self, now: NaiveDateTime) -> Result<ReminderDraft, &'static str> {
        if self.title.trim().is_empty() {
            return Err("Chưa có nội dung nhắc.");
        }
        let at = parse_field(&self.at).ok_or("Chọn ngày giờ nhắc.")?;
        if at <= now {
            return Err("Giờ nhắc phải sau lúc này.");
        }
        let start_ms = to_ms(at).ok_or("Chọn ngày giờ nhắc khác.")?;
        Ok(ReminderDraft { title: nfc(self.title.trim()).into_owned(), start_ms, repeat: self.repeat })
    }
}

/// Moments offered at one press, those that are still to come.
pub fn moments(now: NaiveDateTime) -> Vec<(&'static str, NaiveDateTime)> {
    let at = |day: NaiveDate, hour, minute| day.and_time(NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or_default());
    let today = now.date();
    let after = |days: i64| today.checked_add_signed(Duration::days(days));
    let to_monday = 7 - i64::from(today.weekday().num_days_from_monday());
    let all = [
        ("Chiều nay 14:00", Some(at(today, 14, 0))),
        ("Sáng mai 08:00", after(1).map(|day| at(day, 8, 0))),
        ("Thứ Hai 08:30", after(to_monday).map(|day| at(day, 8, 30))),
    ];
    all.into_iter().filter_map(|(name, at)| Some((name, at.filter(|at| *at > now)?))).collect()
}

/// The tile of a calendar: the day of the week in short, and the number of the day.
pub fn calendar_tile(at: NaiveDateTime) -> (&'static str, String) {
    let weekday = at.weekday().num_days_from_monday() as usize;
    (WEEKDAYS[weekday], at.day().to_string())
}

/// "08:30, Thứ Hai 04/01/2027".
pub fn moment_line(at: NaiveDateTime) -> String {
    let weekday = WEEKDAY_NAMES[at.weekday().num_days_from_monday() as usize];
    format!("{}, {weekday} {}", at.format("%H:%M"), at.format("%d/%m/%Y"))
}

/// "Lặp lại hằng tuần"; nothing for a reminder that comes once.
pub fn repeat_line(repeat: Repeat) -> Option<String> {
    (repeat != Repeat::Never).then(|| format!("Lặp lại {}", repeat.label().to_lowercase()))
}

/// Line below a reminder in a list: whose it is, when, and how often.
pub fn list_line(reminder: &SharedReminder, is_group: bool, now: NaiveDateTime, now_ms: i64) -> String {
    let whose = if is_group { "Cả nhóm" } else { "Cả hai" };
    let Some(at) = crate::clock::local_datetime(reminder.next_ms(now_ms)).map(|at| at.naive_local()) else {
        return whose.to_owned();
    };
    let mut line = format!("{whose} · {}", near_moment(at, now));
    if reminder.repeat != Repeat::Never {
        line = format!("{line} · {}", reminder.repeat.label().to_lowercase());
    }
    line
}

/// "15:00 hôm nay", "08:30 Thứ Hai" within a week, else with the date.
pub fn near_moment(at: NaiveDateTime, now: NaiveDateTime) -> String {
    let days = (at.date() - now.date()).num_days();
    let day = match days {
        0 => "hôm nay".to_owned(),
        1 => "ngày mai".to_owned(),
        2..=6 => WEEKDAY_NAMES[at.weekday().num_days_from_monday() as usize].to_owned(),
        _ => at.format("%d/%m/%Y").to_string(),
    };
    format!("{} {day}", at.format("%H:%M"))
}

/// Who made a reminder: "Bạn tạo", "Hoàng Vy tạo". `name_of` gives a known name.
pub fn made_by(creator: &str, own_id: &str, name_of: impl Fn(&str) -> Option<String>) -> Option<String> {
    if creator.is_empty() {
        return None;
    }
    if creator == own_id {
        return Some("Bạn tạo".to_owned());
    }
    name_of(creator).map(|name| format!("{name} tạo"))
}

/// The people whose cards are sent.
#[derive(Debug, Clone, Default)]
pub struct CardPick {
    pub query: String,
    /// The signed-in account.
    pub own: Candidate,
    /// In the order picked.
    pub picked: Vec<Candidate>,
    pub with_phone: bool,
}

/// The row of the account itself.
pub const OWN_CARD: &str = "Danh thiếp của tôi";

impl CardPick {
    pub fn is_picked(&self, id: &str) -> bool {
        self.picked.iter().any(|person| person.id == id)
    }

    pub fn toggle(&mut self, person: &Candidate) {
        if self.is_picked(&person.id) {
            self.picked.retain(|other| other.id != person.id);
        } else {
            self.picked.push(person.clone());
        }
    }

    /// The account itself, unless the search is for others.
    pub fn own_row(&self) -> Option<&Candidate> {
        let query = fold_vn_search(&nfc(self.query.trim()));
        let is_meant = |text: &str| fold_vn_search(&nfc(text)).contains(&query);
        (query.is_empty() || is_meant(OWN_CARD) || is_meant(&self.own.name)).then_some(&self.own)
    }

    pub fn button(&self) -> String {
        match self.picked.len() {
            0 | 1 => "Gửi danh thiếp".to_owned(),
            count => format!("Gửi {count} danh thiếp"),
        }
    }

    /// Whose number is meant to be sent but not known here, in words.
    pub fn unknown_numbers(&self, phone_of: impl Fn(&str) -> Option<String>) -> Option<String> {
        if !self.with_phone {
            return None;
        }
        let unknown: Vec<&str> =
            self.picked.iter().filter(|person| phone_of(&person.id).is_none()).map(|person| person.name.as_str()).collect();
        match unknown.as_slice() {
            [] => None,
            [name] => Some(format!("Máy này chưa biết số của {name}, nên danh thiếp chỉ có tên và ảnh.")),
            [_, _, ..] => {
                Some(format!("Máy này chưa biết số của {} người, nên danh thiếp của họ chỉ có tên và ảnh.", unknown.len()))
            }
        }
    }

    /// The cards to send, with the numbers that are known if they are wanted.
    pub fn cards(&self, phone_of: impl Fn(&str) -> Option<String>) -> Vec<SharedPerson> {
        let card = |person: &Candidate| SharedPerson {
            id: person.id.clone(),
            name: person.name.clone(),
            avatar: person.avatar.clone(),
            phone: if self.with_phone { phone_of(&person.id) } else { None },
        };
        self.picked.iter().map(card).collect()
    }
}

/// Places in [`BANKS`] of the banks whose name holds what is typed.
pub fn banks_like(query: &str) -> Vec<usize> {
    let query = fold_vn_search(&nfc(query.trim()));
    let is_like = |name: &str| query.is_empty() || fold_vn_search(name).contains(&query);
    BANKS.iter().enumerate().filter(|(_, bank)| is_like(bank.name)).map(|(place, _)| place).collect()
}

/// Who sees an account number that is sent. `others`: how many people are in the group, if known.
pub fn account_reach(name: &str, is_group: bool, members: Option<u64>) -> String {
    match (is_group, members) {
        (false, _) => format!("Gửi tới {name}."),
        (true, Some(count)) => {
            format!("Gửi tới nhóm {name} ({count} thành viên). Mọi người trong nhóm đều thấy số này.")
        }
        (true, None) => format!("Gửi tới nhóm {name}. Mọi người trong nhóm đều thấy số này."),
    }
}

/// A QR code as black and white squares with a white edge around them, `scale` pixels to a square.
/// `None` when the text does not fit.
pub fn code_picture(text: &str, scale: u32) -> Option<image::RgbaImage> {
    const EDGE: u32 = 4;
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let width = u32::try_from(code.width()).ok()?;
    let side = (width + 2 * EDGE) * scale.max(1);
    let is_dark = |x: u32, y: u32| {
        let place = |at: u32| (at / scale.max(1)).checked_sub(EDGE).filter(|at| *at < width);
        match (place(x), place(y)) {
            (Some(x), Some(y)) => code[(x as usize, y as usize)] == qrcode::Color::Dark,
            _ => false,
        }
    };
    let ink = |dark| if dark { image::Rgba([17, 17, 17, 255]) } else { image::Rgba([255, 255, 255, 255]) };
    Some(image::RgbaImage::from_fn(side, side, |x, y| ink(is_dark(x, y))))
}
