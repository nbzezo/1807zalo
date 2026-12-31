//! "Thông tin cá nhân" as it is being changed.

use chrono::NaiveDate;

use crate::own_profile::OwnDetails;

pub const NAME_REFUSED: &str = "Zalo không nhận tên này. Tên cũ vẫn được giữ.";
pub const NO_NETWORK_SAVE: &str = "Chưa lưu được vì mất mạng. Nội dung bạn sửa vẫn còn đây.";
const BAD_DAY: &str = "Ngày sinh chưa đúng. Ví dụ: 25/12/1990.";
const DAY: &str = "%d/%m/%Y";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetailsForm {
    /// As Zalo has them.
    pub before: OwnDetails,
    /// As typed; the day of birth is in [`Self::birthday`].
    pub now: OwnDetails,
    pub birthday: String,
}

/// The day that `text` means. The year has all its digits.
fn day_of(text: &str) -> Option<NaiveDate> {
    let text = text.trim().replace(['-', '.', ' '], "/");
    let has_year = text.rsplit('/').next().is_some_and(|year| year.len() == 4);
    NaiveDate::parse_from_str(&text, DAY).ok().filter(|_| has_year)
}

impl DetailsForm {
    pub fn of(details: OwnDetails) -> Self {
        let birthday = details.birthday.map(|day| day.format(DAY).to_string()).unwrap_or_default();
        Self { before: details.clone(), now: details, birthday }
    }

    /// Whether anything differs from what Zalo has.
    pub fn is_changed(&self) -> bool {
        let mut now = self.now.clone();
        let is_day_typed = self.birthday.trim() != Self::of(self.before.clone()).birthday;
        now.birthday = self.before.birthday;
        is_day_typed || now.changes_profile(&self.before) || now.changes_bio(&self.before)
    }

    /// Whether the name is another one.
    pub fn renames(&self) -> bool {
        self.now.name.trim() != self.before.name.trim()
    }

    /// What to save, or what is wrong. A day of birth cannot be taken away again.
    pub fn changes(&self, today: NaiveDate) -> Result<OwnDetails, &'static str> {
        let mut now = self.now.clone();
        now.birthday = match self.birthday.trim() {
            "" if self.before.birthday.is_none() => None,
            text => Some(day_of(text).ok_or(BAD_DAY)?),
        };
        now.fault(today).map_or(Ok(now), Err)
    }
}
