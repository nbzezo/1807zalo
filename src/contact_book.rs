//! The imported address book of one account and the slow queue that finds who of it uses Zalo.
//!
//! Everything lives in the account's own database: phone numbers never leave it except in the
//! lookup request itself, and are never logged. Zalo limits phone lookups, so the queue is slow on
//! purpose: one number at a time, a daily cap, a long pause when the server refuses. Its state is
//! stored, so it continues after a restart, and a number that was answered is not asked again.

use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// Shortest pause between two lookups, in seconds.
pub const LOOKUP_GAP_SECS: i64 = 20;
/// Random extra added to each pause, so requests do not come at a fixed beat.
pub const LOOKUP_JITTER_SECS: i64 = 20;
/// Lookups per local calendar day.
pub const DAILY_LOOKUPS: i64 = 100;
/// Pause after the server refuses a lookup for any reason other than "not found". It doubles
/// with each refusal in a row, up to [`MAX_REFUSED_PAUSE_SECS`].
pub const REFUSED_PAUSE_SECS: i64 = 6 * 3600;
pub const MAX_REFUSED_PAUSE_SECS: i64 = 48 * 3600;
/// Pause after a network failure.
pub const NETWORK_PAUSE_SECS: i64 = 10 * 60;
/// Failed tries after which a number is left alone.
pub const MAX_ATTEMPTS: i64 = 3;

/// Schema step 23.
pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS contact_phones (
        phone TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        imported_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS contact_lookups (
        phone TEXT PRIMARY KEY,
        state INTEGER NOT NULL DEFAULT 0,
        user_id TEXT NOT NULL DEFAULT '',
        zalo_name TEXT NOT NULL DEFAULT '',
        avatar TEXT NOT NULL DEFAULT '',
        looked_up_at INTEGER NOT NULL DEFAULT 0,
        attempts INTEGER NOT NULL DEFAULT 0
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS contact_queue (
        key TEXT PRIMARY KEY,
        value INTEGER NOT NULL
    ) WITHOUT ROWID;
";

/// What is known about the Zalo account behind a number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LookupState {
    #[default]
    Waiting,
    Found,
    /// Not on Zalo, or the owner hides from phone search; the server does not tell which.
    NotFound,
    /// Failed [`MAX_ATTEMPTS`] times.
    GaveUp,
}

impl LookupState {
    fn from_db(state: i64, attempts: i64) -> Self {
        match state {
            1 => Self::Found,
            2 => Self::NotFound,
            _ if attempts >= MAX_ATTEMPTS => Self::GaveUp,
            _ => Self::Waiting,
        }
    }
}

/// One number of the address book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookEntry {
    /// Canonical number (see [`crate::contact_import::normalize_phone`]).
    pub phone: String,
    pub name: String,
    pub state: LookupState,
    pub user_id: String,
    pub zalo_name: String,
    pub avatar: String,
}

/// Stored state of the lookup queue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueState {
    /// The user stopped it.
    pub paused: bool,
    /// Local day number of `used`.
    pub day: i64,
    pub used: i64,
    /// Unix seconds of the last lookup.
    pub last_at: i64,
    /// Unix seconds before which nothing is asked.
    pub wait_until: i64,
    /// Refusals in a row.
    pub refusals: i64,
}

/// What the queue may do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Go,
    Paused,
    /// The daily cap is reached.
    DayDone,
    /// Wait until this Unix time.
    WaitUntil(i64),
}

/// How a lookup ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Found { user_id: String, zalo_name: String, avatar: String },
    NotFound,
    /// The server answered with another error, which may be its rate limit.
    Refused,
    Network,
}

/// Decide whether the next lookup may run at `now` on local day `today`; `jitter` is a random
/// number of seconds from 0 to [`LOOKUP_JITTER_SECS`]. A clock that was set back cannot stop the
/// queue for longer than one gap or pause.
pub fn next_turn(queue: &QueueState, now: i64, today: i64, jitter: i64) -> Turn {
    if queue.paused {
        return Turn::Paused;
    }
    if queue.day == today && queue.used >= DAILY_LOOKUPS {
        return Turn::DayDone;
    }
    let gap = LOOKUP_GAP_SECS + jitter.clamp(0, LOOKUP_JITTER_SECS);
    let after_last = queue.last_at.min(now).saturating_add(gap);
    let ready_at = after_last.max(queue.wait_until.min(now.saturating_add(MAX_REFUSED_PAUSE_SECS)));
    if now >= ready_at {
        Turn::Go
    } else {
        Turn::WaitUntil(ready_at)
    }
}

/// Seconds of [`next_turn`]'s jitter: steady between two lookups and different after each.
pub fn jitter_after(last_at: i64) -> i64 {
    last_at.wrapping_mul(7919).rem_euclid(LOOKUP_JITTER_SECS + 1)
}

/// Queue state once a lookup is about to be sent.
pub fn counted(queue: &QueueState, now: i64, today: i64) -> QueueState {
    let used = if queue.day == today { queue.used + 1 } else { 1 };
    QueueState { used, day: today, last_at: now, ..*queue }
}

/// Queue state after a [`counted`] lookup that ended with `outcome`.
pub fn after_lookup(queue: &QueueState, outcome: &Outcome, now: i64) -> QueueState {
    let mut next = *queue;
    match outcome {
        Outcome::Found { .. } | Outcome::NotFound => next.refusals = 0,
        Outcome::Refused => {
            let doublings = u32::try_from(queue.refusals.clamp(0, 8)).unwrap_or(0);
            let pause = REFUSED_PAUSE_SECS.saturating_mul(1 << doublings).min(MAX_REFUSED_PAUSE_SECS);
            next.wait_until = now + pause;
            next.refusals = queue.refusals + 1;
        }
        Outcome::Network => next.wait_until = now + NETWORK_PAUSE_SECS,
    }
    next
}

/// Read the stored queue state.
///
/// # Errors
/// Returns the SQLite error.
pub fn load_queue(conn: &Connection) -> Result<QueueState> {
    let mut stmt = conn.prepare("SELECT key, value FROM contact_queue")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let values = rows.collect::<rusqlite::Result<HashMap<String, i64>>>()?;
    let get = |key: &str| values.get(key).copied().unwrap_or(0);
    Ok(QueueState {
        paused: get("paused") != 0,
        day: get("day"),
        used: get("used"),
        last_at: get("last_at"),
        wait_until: get("wait_until"),
        refusals: get("refusals"),
    })
}

fn put(conn: &Connection, key: &str, value: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO contact_queue(key, value) VALUES(?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Stop or continue the lookups.
///
/// # Errors
/// Returns the SQLite error.
pub fn set_paused(conn: &Connection, paused: bool) -> Result<()> {
    put(conn, "paused", i64::from(paused))
}

/// Add an import (canonical phone → name). Numbers already present take the new name; answers
/// already known stay. Returns how many numbers are new.
///
/// # Errors
/// Returns the SQLite error; nothing is stored then.
pub fn import(conn: &mut Connection, names: &BTreeMap<String, String>, now: i64) -> Result<usize> {
    let tx = conn.transaction()?;
    let count = |tx: &Connection| tx.query_row("SELECT COUNT(*) FROM contact_phones", [], |r| r.get::<_, i64>(0));
    let before = count(&tx)?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO contact_phones(phone, name, imported_at) VALUES(?1, ?2, ?3)
             ON CONFLICT(phone) DO UPDATE SET
                 name = CASE WHEN excluded.name != '' THEN excluded.name ELSE name END,
                 imported_at = excluded.imported_at",
        )?;
        for (phone, name) in names {
            insert.execute(params![phone, name, now])?;
        }
    }
    let added = count(&tx)? - before;
    tx.commit()?;
    Ok(usize::try_from(added).unwrap_or(0))
}

/// Delete the imported names and numbers together with the lookup answers. The daily count stays,
/// so importing again does not raise the cap.
///
/// # Errors
/// Returns the SQLite error.
pub fn clear(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM contact_phones", [])?;
    tx.execute("DELETE FROM contact_lookups", [])?;
    Ok(tx.commit()?)
}

/// Every number of the address book with what is known about it.
///
/// # Errors
/// Returns the SQLite error.
pub fn load(conn: &Connection) -> Result<Vec<BookEntry>> {
    let mut stmt = conn.prepare(
        "SELECT p.phone, p.name, COALESCE(l.state, 0), COALESCE(l.attempts, 0),
                COALESCE(l.user_id, ''), COALESCE(l.zalo_name, ''), COALESCE(l.avatar, '')
         FROM contact_phones p LEFT JOIN contact_lookups l ON l.phone = p.phone
         ORDER BY p.phone",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(BookEntry {
            phone: r.get(0)?,
            name: r.get(1)?,
            state: LookupState::from_db(r.get(2)?, r.get(3)?),
            user_id: r.get(4)?,
            zalo_name: r.get(5)?,
            avatar: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The number to look up next: never tried ones first, then failed ones. `None` when nothing
/// waits.
///
/// # Errors
/// Returns the SQLite error.
pub fn next_waiting(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT p.phone FROM contact_phones p LEFT JOIN contact_lookups l ON l.phone = p.phone
             WHERE COALESCE(l.state, 0) = 0 AND COALESCE(l.attempts, 0) < ?1
             ORDER BY COALESCE(l.attempts, 0), p.imported_at, p.phone LIMIT 1",
            [MAX_ATTEMPTS],
            |r| r.get(0),
        )
        .optional()?)
}

/// Count a lookup against the queue before it is sent, so a crash cannot repeat it for free.
///
/// # Errors
/// Returns the SQLite error; the lookup must not run then.
pub fn begin_lookup(conn: &Connection, now: i64, today: i64) -> Result<()> {
    let next = counted(&load_queue(conn)?, now, today);
    put(conn, "used", next.used)?;
    put(conn, "day", next.day)?;
    put(conn, "last_at", next.last_at)
}

/// Store how the lookup of `phone`, already counted by [`begin_lookup`], ended. The answer is
/// dropped when the number was deleted meanwhile. A network failure says nothing about the number,
/// so it does not use up a try.
///
/// # Errors
/// Returns the SQLite error; nothing is stored then.
pub fn finish_lookup(conn: &mut Connection, phone: &str, outcome: &Outcome, now: i64) -> Result<()> {
    let tx = conn.transaction()?;
    let next = after_lookup(&load_queue(&tx)?, outcome, now);
    put(&tx, "wait_until", next.wait_until)?;
    put(&tx, "refusals", next.refusals)?;
    let (state, user_id, zalo_name, avatar) = match outcome {
        Outcome::Found { user_id, zalo_name, avatar } => (1, user_id.as_str(), zalo_name.as_str(), avatar.as_str()),
        Outcome::NotFound => (2, "", "", ""),
        Outcome::Refused | Outcome::Network => (0, "", "", ""),
    };
    let attempts = i64::from(*outcome != Outcome::Network);
    tx.execute(
        "INSERT INTO contact_lookups(phone, state, user_id, zalo_name, avatar, looked_up_at, attempts)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
         WHERE EXISTS (SELECT 1 FROM contact_phones WHERE phone = ?1)
         ON CONFLICT(phone) DO UPDATE SET state = excluded.state, user_id = excluded.user_id,
             zalo_name = excluded.zalo_name, avatar = excluded.avatar,
             looked_up_at = excluded.looked_up_at, attempts = attempts + excluded.attempts",
        params![phone, state, user_id, zalo_name, avatar, now, attempts],
    )?;
    tx.commit()?;
    Ok(())
}

/// Group of the address book page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BookGroup {
    Friend,
    OnZalo,
    Waiting,
    NotOnZalo,
}

/// Which group an entry belongs to; `is_friend` tells whether a user id is a Zalo friend.
pub fn group_of(entry: &BookEntry, is_friend: impl Fn(&str) -> bool) -> BookGroup {
    match entry.state {
        LookupState::Found if is_friend(&entry.user_id) => BookGroup::Friend,
        LookupState::Found => BookGroup::OnZalo,
        LookupState::NotFound => BookGroup::NotOnZalo,
        LookupState::Waiting | LookupState::GaveUp => BookGroup::Waiting,
    }
}

/// Main and secondary name of a person who is both on Zalo and in the address book.
///
/// `shown` is the conversation's name and `is_contact_name` whether it came from the friend list
/// or a local rename. A contact name that differs from the Zalo name is the user's own "tên gợi
/// nhớ" and always comes first. After it, the Zalo name leads and the address book name follows as
/// "Danh bạ: …", or the other way round with `prefer_book`.
pub fn display_names(
    shown: &str,
    is_contact_name: bool,
    zalo_name: &str,
    book_name: &str,
    prefer_book: bool,
) -> (String, Option<String>) {
    let same = |a: &str, b: &str| crate::vn_search::fold_vn_search(a.trim()) == crate::vn_search::fold_vn_search(b.trim());
    let (shown, zalo_name, book_name) = (shown.trim(), zalo_name.trim(), book_name.trim());
    if book_name.is_empty() {
        return (shown.to_owned(), None);
    }
    let main = if shown.is_empty() { zalo_name } else { shown };
    let has_alias = is_contact_name && !zalo_name.is_empty() && !same(main, zalo_name);
    let (main, label, second) = if prefer_book && !has_alias {
        (book_name, "Zalo", main)
    } else {
        (main, "Danh bạ", book_name)
    };
    let second = (!second.is_empty() && !same(main, second)).then(|| format!("{label}: {second}"));
    (main.to_owned(), second)
}

/// Whether a search matches the address book side of an entry: its name, its Zalo name, or its
/// number typed in any usual form (at least three digits).
pub fn matches(entry: &BookEntry, query: &crate::vn_search::NameQuery, raw_query: &str) -> bool {
    if query.matches(&entry.name) || query.matches(&entry.zalo_name) {
        return true;
    }
    let raw = raw_query.trim();
    if raw.is_empty() || raw.chars().any(|c| !c.is_ascii_digit() && !matches!(c, '+' | ' ' | '.' | '-' | '(' | ')')) {
        return false;
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.strip_prefix('0').unwrap_or(&digits);
    digits.len() >= 3 && entry.phone.contains(digits)
}

/// Shown above the import buttons: what is stored, what is sent, and why it is slow.
pub const ABOUT: &str = "Nhập danh bạ để biết ai đang dùng Zalo. Danh bạ lưu trên máy này (và trong bản sao lưu mã hóa, nếu bạn bật sao lưu); khi dò, ứng dụng gửi lần lượt từng số tới Zalo để hỏi tài khoản. Zalo hạn chế việc tìm theo số nên ứng dụng dò chậm và có giới hạn mỗi ngày. Ứng dụng không tự gửi lời mời kết bạn.";

/// A wait longer than this is a pause worth telling, not the gap between two lookups.
const LONG_WAIT_SECS: i64 = 2 * LOOKUP_GAP_SECS + LOOKUP_JITTER_SECS;

/// Where an import comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookSource {
    Google,
    File,
}

impl BookSource {
    /// Text shown while the import runs.
    pub fn progress_text(self) -> &'static str {
        match self {
            Self::Google => "Hãy đăng nhập Google và bấm cho phép trong trình duyệt…",
            Self::File => "Đang nhập tệp danh bạ…",
        }
    }
}

/// What an import brought in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Imported {
    /// Mobile numbers in the source.
    pub phones: usize,
    /// How many of them are new.
    pub added: usize,
}

impl Imported {
    pub fn toast(&self) -> String {
        format!("Đã nhập {} số di động, {} số mới", self.phones, self.added)
    }
}

/// Unix seconds and the local day number the daily cap counts by.
pub fn clock() -> (i64, i64) {
    use chrono::Datelike;
    let now = chrono::Local::now();
    (now.timestamp(), i64::from(now.date_naive().num_days_from_ce()))
}

impl BookGroup {
    /// The groups in the order the page shows them.
    pub const ALL: [Self; 4] = [Self::Friend, Self::OnZalo, Self::NotOnZalo, Self::Waiting];

    pub fn title(self) -> &'static str {
        match self {
            Self::Friend => "Đã là bạn",
            Self::OnZalo => "Có Zalo, chưa kết bạn",
            Self::NotOnZalo => "Chưa dùng Zalo hoặc ẩn tìm kiếm",
            Self::Waiting => "Đang chờ dò",
        }
    }

    /// Whether its rows offer "Nhắn tin".
    pub fn can_message(self) -> bool {
        matches!(self, Self::Friend | Self::OnZalo)
    }

    /// Whether its rows offer "Kết bạn"; a request goes out only when the user clicks it.
    pub fn can_add_friend(self) -> bool {
        self == Self::OnZalo
    }
}

/// The address book of one account as the window holds it: the rows, who they are on Zalo, and
/// the state of the queue.
#[derive(Debug, Clone, Default)]
pub struct AddressBook {
    entries: Vec<BookEntry>,
    /// Zalo user id → index in `entries`.
    by_user: HashMap<String, usize>,
    pub queue: QueueState,
}

/// Name and detail line of one row of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowText {
    pub name: String,
    pub detail: String,
}

impl AddressBook {
    pub fn new(entries: Vec<BookEntry>, queue: QueueState) -> Self {
        let by_user = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.state == LookupState::Found && !e.user_id.is_empty())
            .map(|(i, e)| (e.user_id.clone(), i))
            .collect();
        Self { entries, by_user, queue }
    }

    /// Read it from the account database.
    ///
    /// # Errors
    /// Returns the SQLite error.
    pub fn read(conn: &Connection) -> Result<Self> {
        Ok(Self::new(load(conn)?, load_queue(conn)?))
    }

    pub fn entries(&self) -> &[BookEntry] {
        &self.entries
    }

    fn of_user(&self, user_id: &str) -> Option<&BookEntry> {
        self.by_user.get(user_id).and_then(|&i| self.entries.get(i))
    }

    /// Main and secondary name of the conversation `id` called `name` (see [`display_names`]).
    pub fn names(&self, (id, name): (&str, &str), is_contact_name: bool, prefer_book: bool) -> (String, Option<String>) {
        let Some(entry) = self.of_user(id) else {
            return (name.to_owned(), None);
        };
        let placeholder = crate::chat::is_placeholder_thread_name(name, id);
        let name = if placeholder { "" } else { name };
        display_names(name, is_contact_name && !placeholder, &entry.zalo_name, &entry.name, prefer_book)
    }

    /// Rank of a conversation whose address book name or number matches the search.
    pub fn search_rank(&self, user_id: &str, query: &crate::vn_search::NameQuery, raw: &str) -> Option<u8> {
        let entry = self.of_user(user_id)?;
        matches(entry, query, raw).then(|| query.rank(&entry.name).unwrap_or(u8::MAX))
    }

    /// Entries that match the search, by group and then by name.
    pub fn rows(&self, raw_query: &str, is_friend: impl Fn(&str) -> bool) -> Vec<(BookGroup, usize)> {
        let query = crate::vn_search::NameQuery::new(raw_query);
        let mut rows: Vec<(BookGroup, String, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches(entry, &query, raw_query))
            .map(|(i, entry)| {
                let name = if entry.name.is_empty() { &entry.zalo_name } else { &entry.name };
                (group_of(entry, &is_friend), crate::vn_search::fold_vn_search(name), i)
            })
            .collect();
        rows.sort();
        rows.into_iter().map(|(group, _, i)| (group, i)).collect()
    }

    /// Text of the row of `entry`; `thread` is the name of its conversation, if there is one, and
    /// whether that is a contact name.
    pub fn row_text(&self, entry: &BookEntry, thread: Option<(&str, bool)>, prefer_book: bool) -> RowText {
        let phone = crate::contact_import::display_phone(&entry.phone);
        let (name, second) = if entry.state == LookupState::Found {
            let (shown, is_contact) = thread.unwrap_or((&entry.zalo_name, false));
            self.names((&entry.user_id, shown), is_contact, prefer_book)
        } else {
            (entry.name.clone(), None)
        };
        let mut detail = phone.clone();
        if let Some(second) = second {
            detail = format!("{detail} · {second}");
        }
        if entry.state == LookupState::GaveUp {
            detail.push_str(" · Không dò được, hãy tìm thủ công");
        }
        RowText { name: if name.is_empty() { phone } else { name }, detail }
    }

    /// Numbers the queue still has to ask about.
    pub fn waiting(&self) -> usize {
        self.entries.iter().filter(|e| e.state == LookupState::Waiting).count()
    }

    /// Progress line of the page.
    pub fn progress_text(&self, now: i64, today: i64) -> String {
        let (total, waiting) = (self.entries.len(), self.waiting());
        let used = if self.queue.day == today { self.queue.used } else { 0 };
        let state = match next_turn(&self.queue, now, today, 0) {
            _ if waiting == 0 => "đã dò xong".to_owned(),
            Turn::Paused => "đang tạm dừng".to_owned(),
            Turn::DayDone => "hết lượt hôm nay, ngày mai dò tiếp".to_owned(),
            Turn::WaitUntil(at) if at - now > LONG_WAIT_SECS => {
                let at = chrono::DateTime::from_timestamp(at, 0).map(|t| t.with_timezone(&chrono::Local));
                let at = at.map(|t| t.format("%H:%M %d/%m").to_string()).unwrap_or_default();
                format!("tạm nghỉ vì mạng lỗi hoặc Zalo từ chối, dò tiếp lúc {at}")
            }
            Turn::Go | Turn::WaitUntil(_) => "đang dò".to_owned(),
        };
        format!("Đã dò {}/{total} số · hôm nay {used}/{DAILY_LOOKUPS} lượt · {state}", total - waiting)
    }
}

/// What the worker and the store writer tell the window about the address book.
pub enum PhoneBookEvent {
    Loaded(Result<AddressBook, String>),
    /// `Ok(None)` when the user cancelled.
    Imported(Result<Option<Imported>, String>),
}
