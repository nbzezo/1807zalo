//! Personal notes belong to an account and never share group-note storage.

use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::labels::{self, LabelTarget, Labels};
use crate::note_blocks::{self, NoteBlock};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub text: String,
    pub checked: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteColor {
    #[default]
    Default,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Lime,
    Teal,
    Indigo,
    Pink,
    Brown,
    Gray,
}

impl NoteColor {
    /// Picker order: neutral first, then the paper colors around the hue wheel.
    pub const PICKER: [NoteColor; 13] = [
        NoteColor::Default,
        NoteColor::Yellow,
        NoteColor::Lime,
        NoteColor::Green,
        NoteColor::Teal,
        NoteColor::Blue,
        NoteColor::Indigo,
        NoteColor::Purple,
        NoteColor::Pink,
        NoteColor::Red,
        NoteColor::Orange,
        NoteColor::Brown,
        NoteColor::Gray,
    ];

    /// The paper of a new note: the color that the notes `used` have least. `seed` chooses among equals.
    pub fn for_new_note(used: impl IntoIterator<Item = NoteColor>, seed: u64) -> NoteColor {
        let colors = &Self::PICKER[1..];
        let mut counts = vec![0_usize; colors.len()];
        for color in used {
            if let Some(at) = colors.iter().position(|other| *other == color) {
                counts[at] += 1;
            }
        }
        let least = counts.iter().min().copied().unwrap_or_default();
        let free: Vec<_> = colors.iter().zip(&counts).filter(|(_, count)| **count == least).map(|(color, _)| *color).collect();
        free[(seed % free.len() as u64) as usize]
    }

    /// Vietnamese name for tooltips and screen readers.
    pub fn name(self) -> &'static str {
        match self {
            NoteColor::Default => "Mặc định",
            NoteColor::Yellow => "Vàng",
            NoteColor::Lime => "Xanh chanh",
            NoteColor::Green => "Xanh lá",
            NoteColor::Teal => "Xanh ngọc",
            NoteColor::Blue => "Xanh dương",
            NoteColor::Indigo => "Chàm",
            NoteColor::Purple => "Tím",
            NoteColor::Pink => "Hồng",
            NoteColor::Red => "Đỏ",
            NoteColor::Orange => "Cam",
            NoteColor::Brown => "Nâu",
            NoteColor::Gray => "Xám",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteRepeat {
    Once,
    Daily,
    Weekly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteReminder {
    pub due_at_ms: i64,
    pub repeat: NoteRepeat,
    /// Legacy checkpoint; new delivery acknowledgements live outside the editable note snapshot.
    pub last_delivered_at_ms: Option<i64>,
}

/// Conversation references deliberately have no download URL or cached payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageSource {
    pub thread_id: String,
    pub message_id: String,
    pub file_id: Option<String>,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum NoteAttachment {
    /// Relative to the account's owned attachment directory, never the original path.
    LocalCopy {
        relative_path: String,
        display_name: String,
        is_image: bool,
    },
    Conversation {
        source: MessageSource,
    },
}

impl NoteAttachment {
    /// The message whose file this is; `None` for an own copy.
    pub fn source(&self) -> Option<&MessageSource> {
        match self {
            Self::Conversation { source } => Some(source),
            Self::LocalCopy { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonalNote {
    pub account_id: String,
    pub id: Option<i64>,
    pub revision: i64,
    pub title: String,
    pub body: String,
    pub checklist: Vec<ChecklistItem>,
    pub color: NoteColor,
    pub pinned: bool,
    pub archived: bool,
    pub deleted_at_ms: Option<i64>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub reminder: Option<NoteReminder>,
    pub source: Option<MessageSource>,
    pub attachments: Vec<NoteAttachment>,
    pub label_ids: Vec<i64>,
    /// Content as blocks; `body` and `checklist` are derived from it (see
    /// [`crate::note_blocks`]). Empty on a note never opened in the block editor.
    pub blocks: Vec<NoteBlock>,
    /// The note this one is a subpage of.
    pub parent_id: Option<i64>,
    /// Sources of the notes this one lies inside, read along with it.
    pub inherited: Vec<MessageSource>,
}

impl PersonalNote {
    /// The messages and files this note, or one it lies inside, was made from.
    pub fn sources(&self) -> impl Iterator<Item = &MessageSource> {
        let files = self.attachments.iter().filter_map(NoteAttachment::source);
        let quotes = self.blocks.iter().filter_map(|block| block.source.as_ref());
        self.source.iter().chain(files).chain(quotes).chain(&self.inherited)
    }

    /// Conversations [`Self::sources`] lie in.
    pub fn conversations(&self) -> impl Iterator<Item = &str> {
        self.sources().map(|source| source.thread_id.as_str())
    }

    /// Every stored note was deleted: go on as a new one, which nothing stored belongs to.
    pub fn begin_anew(&mut self) {
        (self.id, self.revision, self.parent_id) = (None, 0, None);
        self.label_ids.clear();
    }

    pub fn new(account: &str) -> Result<Self> {
        validate_account(account)?;
        Ok(Self {
            account_id: account.to_owned(),
            id: None,
            revision: 0,
            title: String::new(),
            body: String::new(),
            checklist: Vec::new(),
            color: NoteColor::Default,
            pinned: false,
            archived: false,
            deleted_at_ms: None,
            created_at_ms: 0,
            updated_at_ms: 0,
            reminder: None,
            source: None,
            attachments: Vec::new(),
            label_ids: Vec::new(),
            blocks: Vec::new(),
            parent_id: None,
            inherited: Vec::new(),
        })
    }

    /// The title the text of the note gives it: its first line, without marks and cut at a word. An
    /// emoji in front is left out, as it would read as the icon of the page. Empty while nothing is written.
    pub fn text_title(&self) -> String {
        let blocks = self.content_blocks();
        let line = blocks.iter().find_map(|block| {
            let text = note_blocks::plain(&block.text);
            let mut line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
            while page_icon(line).is_some() {
                line = title_without_icon(line);
            }
            (block.has_words() && !line.is_empty()).then(|| line.split_whitespace().collect::<Vec<_>>().join(" "))
        });
        line.map_or_else(String::new, |line| cut_at_word(&line, TITLE_CHARS))
    }

    /// Whether the title is the one its text gives it.
    pub fn is_titled_by_text(&self) -> bool {
        let title = title_without_icon(&self.title).trim();
        !title.is_empty() && title == self.text_title()
    }

    /// The blocks to show below the title, at the same places, without a first line that repeats it.
    pub fn blocks_below_title(&self) -> Vec<NoteBlock> {
        let mut blocks = self.content_blocks();
        let title = title_without_icon(&self.title).trim();
        let first = blocks.iter_mut().find(|block| !block.is_empty());
        let plain_text = |block: &&mut NoteBlock| {
            use crate::note_blocks::BlockKind::{Heading1, Heading2, Heading3, Text};
            matches!(block.kind, Text | Heading1 | Heading2 | Heading3)
        };
        if let Some(block) = first.filter(plain_text) {
            let (line, rest) = block.text.trim_start().split_once('\n').unwrap_or((&block.text, ""));
            if !title.is_empty() && note_blocks::plain(line).trim() == title {
                block.text = rest.to_owned();
            }
        }
        blocks
    }

    /// Give the note the title of its text, behind its icon.
    pub fn title_by_text(&mut self) {
        let icon = page_icon(&self.title).map(str::to_owned);
        self.title = with_page_icon(&self.text_title(), icon.as_deref());
    }

    /// Replace the content with `blocks`, deriving `body` and `checklist` from them.
    pub fn set_blocks(&mut self, blocks: Vec<NoteBlock>) {
        self.body = note_blocks::to_body(&blocks);
        self.checklist = note_blocks::checklist(&blocks);
        self.blocks = blocks;
    }

    /// The blocks to edit or show: the stored ones when they still agree with `body` and
    /// `checklist`, otherwise read from those.
    pub fn content_blocks(&self) -> Vec<NoteBlock> {
        note_blocks::reconcile(&self.blocks, &self.body, &self.checklist)
    }
}

/// Longest title a note gets from its text, in characters.
const TITLE_CHARS: usize = 60;

/// `text` up to the last word that ends within `limit` characters.
fn cut_at_word(text: &str, limit: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(limit) else { return text.to_owned() };
    let head = &text[..end];
    let whole = if text[end..].starts_with(' ') { head } else { head.rsplit_once(' ').map_or(head, |(words, _)| words) };
    format!("{}…", whole.trim_end())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteView {
    All,
    Archive,
    Trash,
}

/// `sort_key` holds the manual board order (drag or Alt+arrow). NULL means "not sorted yet":
/// such notes fall back to their edit time, in the same millisecond range as written keys.
/// New colors were appended to `NoteColor`; serde keeps the old names, so stored notes load.
/// Emoji offered as page icons.
pub const PAGE_ICONS: [&str; 40] = [
    "📄", "📝", "📌", "📎", "📚", "📖", "📅", "🗓", "⏰", "✅", "☑", "⭐", "🔥", "💡", "🎯", "🚀", "📈", "📊", "💼", "🏠",
    "🛒", "💰", "🧾", "📦", "✈", "🚗", "🍜", "☕", "🎉", "🎁", "❤", "👥", "📞", "💬", "📷", "🎵", "⚙", "🔒", "🌱", "🐛",
];

/// Whether `ch` reads as an emoji (the pictographic blocks, plus the joiner and selector that
/// build sequences).
fn emoji_char(ch: char) -> bool {
    matches!(ch as u32, 0x1F000..=0x1FAFF | 0x2190..=0x21FF | 0x2300..=0x23FF | 0x2460..=0x27BF | 0x2900..=0x2BFF | 0x200D | 0xFE0F)
}

/// The page icon: a leading emoji in the title, set apart by a space (Notion keeps it apart;
/// keeping it in the title needs no extra column and shows everywhere the title does).
pub fn page_icon(title: &str) -> Option<&str> {
    let title = title.trim_start();
    let token = title.split(char::is_whitespace).next().filter(|token| !token.is_empty())?;
    (token.chars().count() <= 8 && token.chars().all(emoji_char) && token.chars().next().is_some_and(|ch| ch != '\u{200D}' && ch != '\u{FE0F}')).then_some(token)
}

/// The title without its page icon.
pub fn title_without_icon(title: &str) -> &str {
    match page_icon(title) {
        Some(icon) => title.trim_start()[icon.len()..].trim_start(),
        None => title,
    }
}

/// `title` with `icon` as its page icon (`None` removes it).
pub fn with_page_icon(title: &str, icon: Option<&str>) -> String {
    let rest = title_without_icon(title);
    match icon {
        Some(icon) if rest.is_empty() => format!("{icon} "),
        Some(icon) => format!("{icon} {rest}"),
        None => rest.to_owned(),
    }
}

/// One result of "Tìm trong mọi trang": the note, the first block that matched (none when
/// only the title did) and a short plain-text excerpt around the match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageHit {
    pub note: usize,
    pub block: Option<usize>,
    pub excerpt: String,
}

/// Notes (not in the trash) whose title or block text contains `query`, case-insensitively.
/// Title matches come first; at most `limit` results.
pub fn search_pages(notes: &[PersonalNote], query: &str, limit: usize) -> Vec<PageHit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut titled = Vec::new();
    let mut inside = Vec::new();
    for (at, note) in notes.iter().enumerate().filter(|(_, note)| note.deleted_at_ms.is_none()) {
        let blocks = note.content_blocks();
        let found = blocks.iter().enumerate().find_map(|(index, block)| {
            let text = note_blocks::plain(&block.text);
            text.to_lowercase().contains(&query).then(|| (index, excerpt(&text, &query)))
        });
        if note.title.to_lowercase().contains(&query) {
            let (block, text) = found.map_or((None, String::new()), |(index, text)| (Some(index), text));
            titled.push(PageHit { note: at, block, excerpt: text });
        } else if let Some((index, text)) = found {
            inside.push(PageHit { note: at, block: Some(index), excerpt: text });
        }
    }
    titled.extend(inside);
    titled.truncate(limit);
    titled
}

/// About 80 characters of `text` around the first occurrence of `query` (already lowercase).
fn excerpt(text: &str, query: &str) -> String {
    const SPAN: usize = 80;
    let lower: Vec<char> = text.to_lowercase().chars().collect();
    let chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    let hit = (0..lower.len().saturating_sub(needle.len() - 1)).find(|at| lower[*at..].starts_with(&needle)).unwrap_or(0);
    let start = if lower.len() == chars.len() { hit.saturating_sub(SPAN / 3) } else { 0 };
    let end = (start + SPAN).min(chars.len());
    let mut out: String = chars[start..end].iter().collect::<String>().replace('\n', " ");
    if start > 0 {
        out.insert(0, '…');
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

pub fn ensure_schema(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    apply_schema(&tx)?;
    tx.commit()?;
    Ok(())
}

/// [`ensure_schema`] for a caller that already holds a write transaction (the `user_version`
/// ladder, [`crate::store_migration`]). A schema change here needs a ladder step too.
///
/// # Errors
/// Returns the SQLite error.
pub fn apply_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS personal_notes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id TEXT NOT NULL,
            revision INTEGER NOT NULL CHECK(revision > 0),
            title TEXT NOT NULL, body TEXT NOT NULL, checklist_json TEXT NOT NULL,
            color_json TEXT NOT NULL,
            pinned INTEGER NOT NULL CHECK(pinned IN (0,1)),
            archived INTEGER NOT NULL CHECK(archived IN (0,1)),
            deleted_at_ms INTEGER,
            created_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL,
            reminder_json TEXT, source_json TEXT,
            UNIQUE(account_id,id)
        );
        CREATE INDEX IF NOT EXISTS personal_notes_board
            ON personal_notes(account_id,deleted_at_ms,archived,pinned,updated_at_ms);
        CREATE TABLE IF NOT EXISTS personal_note_attachments (
            account_id TEXT NOT NULL, note_id INTEGER NOT NULL,
            position INTEGER NOT NULL CHECK(position >= 0), payload_json TEXT NOT NULL,
            PRIMARY KEY(account_id,note_id,position),
            FOREIGN KEY(account_id,note_id) REFERENCES personal_notes(account_id,id)
                ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS personal_note_reminder_deliveries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id TEXT NOT NULL, note_id INTEGER NOT NULL,
            schedule_json TEXT NOT NULL,
            claimed_at_ms INTEGER NOT NULL CHECK(claimed_at_ms >= 0),
            acknowledged_at_ms INTEGER CHECK(acknowledged_at_ms >= claimed_at_ms),
            UNIQUE(account_id,note_id),
            FOREIGN KEY(account_id,note_id) REFERENCES personal_notes(account_id,id)
                ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS personal_note_stickies (
            account_id TEXT NOT NULL, note_id INTEGER NOT NULL,
            x REAL NOT NULL, y REAL NOT NULL, width REAL NOT NULL, height REAL NOT NULL,
            on_top INTEGER NOT NULL CHECK(on_top IN (0,1)),
            PRIMARY KEY(account_id,note_id),
            FOREIGN KEY(account_id,note_id) REFERENCES personal_notes(account_id,id)
                ON DELETE CASCADE
        );",
    )?;
    let has_sort_key = conn
        .prepare("SELECT 1 FROM pragma_table_info('personal_notes') WHERE name='sort_key'")?
        .exists([])?;
    if !has_sort_key {
        conn.execute_batch("ALTER TABLE personal_notes ADD COLUMN sort_key REAL;")?;
    }
    for (column, kind) in [("blocks_json", "TEXT"), ("parent_id", "INTEGER")] {
        let exists = conn
            .prepare("SELECT 1 FROM pragma_table_info('personal_notes') WHERE name=?1")?
            .exists([column])?;
        if !exists {
            conn.execute_batch(&format!("ALTER TABLE personal_notes ADD COLUMN {column} {kind};"))?;
        }
    }
    Ok(())
}

/// Where a note pinned to the desktop sits, in logical points of the whole desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickyPlacement {
    pub note_id: i64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub on_top: bool,
}

impl StickyPlacement {
    pub const DEFAULT_WIDTH: f32 = 280.0;
    pub const DEFAULT_HEIGHT: f32 = 300.0;
    pub const MIN_WIDTH: f32 = 200.0;
    pub const MIN_HEIGHT: f32 = 160.0;

    /// Drop non-finite numbers and keep the size within sane bounds.
    pub fn sanitized(mut self) -> Self {
        let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        self.x = finite(self.x, 80.0);
        self.y = finite(self.y, 80.0);
        self.width = finite(self.width, Self::DEFAULT_WIDTH).clamp(Self::MIN_WIDTH, 1200.0);
        self.height = finite(self.height, Self::DEFAULT_HEIGHT).clamp(Self::MIN_HEIGHT, 1200.0);
        self
    }
}

pub struct PersonalNotes<'a> {
    conn: &'a Connection,
    account: &'a str,
}

fn validate_account(account: &str) -> Result<()> {
    if !crate::account_manager::is_safe_uin(account) {
        bail!("Thiếu mã tài khoản hiện tại");
    }
    Ok(())
}

pub(crate) fn validate_source(source: &MessageSource) -> Result<()> {
    if source.thread_id.trim().is_empty() || source.message_id.trim().is_empty() {
        bail!("Thiếu liên kết tin nhắn nguồn");
    }
    Ok(())
}

pub(crate) fn validate_attachment(attachment: &NoteAttachment) -> Result<()> {
    match attachment {
        NoteAttachment::Conversation { source } => validate_source(source),
        NoteAttachment::LocalCopy { relative_path, .. } => {
            // Check both separators even when loading Windows paths on another platform.
            if relative_path.is_empty()
                || relative_path.contains(':')
                || relative_path
                    .split(['/', '\\'])
                    .any(|s| s.is_empty() || s == "." || s == "..")
            {
                bail!("Đường dẫn tệp ghi chú không hợp lệ");
            }
            Ok(())
        }
    }
}

impl<'a> PersonalNotes<'a> {
    /// Read the current schedule and durable checkpoint together; callers cache this off render.
    pub fn reminder_status<T: chrono::TimeZone>(
        &self,
        note_id: i64,
        zone: &T,
    ) -> Result<Option<crate::note_reminders::ReminderStatus>> {
        use crate::note_reminders::{next_occurrence, ReminderStatus};
        type ReminderRow = (String, Option<String>, Option<i64>, Option<i64>);
        let row: Option<ReminderRow> = self
            .conn
            .query_row(
                "SELECT n.reminder_json,d.schedule_json,d.claimed_at_ms,d.acknowledged_at_ms
             FROM personal_notes n LEFT JOIN personal_note_reminder_deliveries d
             ON d.account_id=n.account_id AND d.note_id=n.id
             WHERE n.account_id=?1 AND n.id=?2 AND n.deleted_at_ms IS NULL
             AND n.reminder_json IS NOT NULL",
                params![self.account, note_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((json, delivery_schedule, claimed, acknowledged)) = row else {
            return Ok(None);
        };
        let mut reminder: NoteReminder = serde_json::from_str(&json)?;
        if reminder.due_at_ms < 0 || reminder.last_delivered_at_ms.is_some_and(|last| last < 0) {
            bail!("Thời gian nhắc không hợp lệ");
        }
        if let Some(schedule) = delivery_schedule {
            if schedule != json {
                bail!("Trạng thái lịch nhắc không khớp ghi chú");
            }
            if let Some(acknowledged) = acknowledged {
                reminder.last_delivered_at_ms = Some(acknowledged);
            } else if let Some(claimed) = claimed {
                return Ok(Some(ReminderStatus::Pending(claimed)));
            }
        }
        let next = match reminder.last_delivered_at_ms {
            Some(last) => next_occurrence(&reminder, last, zone)?,
            None => Some(reminder.due_at_ms),
        };
        Ok(Some(
            next.map(ReminderStatus::Scheduled)
                .unwrap_or(ReminderStatus::Completed),
        ))
    }

    /// Claim at most 48 notes atomically, including archive but excluding trash.
    /// Unacknowledged deliveries retain their ID across retries; content revisions never change.
    /// This caps output, not metadata scanning; pending deliveries occupy slots until acknowledged.
    pub fn claim_due_reminders<T: chrono::TimeZone>(
        &self,
        now_ms: i64,
        zone: &T,
    ) -> Result<Vec<crate::note_reminders::NoteReminderClaim>> {
        if now_ms < 0 || !self.conn.is_autocommit() {
            bail!("Không thể nhận lịch nhắc trong giao dịch hoặc thời gian không hợp lệ");
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut claims = Vec::new();
        {
            let mut statement = tx.prepare(
                "SELECT id,reminder_json FROM personal_notes
                 WHERE account_id=?1 AND deleted_at_ms IS NULL AND reminder_json IS NOT NULL
                 ORDER BY id",
            )?;
            let mut rows = statement.query([self.account])?;
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                let mut reminder: NoteReminder = serde_json::from_str(&row.get::<_, String>(1)?)?;
                let schedule_json = serde_json::to_string(&reminder)?;
                let delivery: Option<(i64, String, i64, Option<i64>)> = tx
                    .query_row(
                        "SELECT id,schedule_json,claimed_at_ms,acknowledged_at_ms
                     FROM personal_note_reminder_deliveries WHERE account_id=?1 AND note_id=?2",
                        params![self.account, id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?;
                let mut pending = None;
                if let Some((delivery_id, schedule, claimed, acknowledged)) = delivery {
                    if schedule != schedule_json {
                        bail!("Trạng thái lịch nhắc không khớp ghi chú");
                    }
                    if let Some(acknowledged) = acknowledged {
                        reminder.last_delivered_at_ms = Some(acknowledged);
                    } else {
                        pending = Some((delivery_id, claimed));
                    }
                }
                if let Some((delivery_id, claimed_at_ms)) = pending {
                    claims.push(crate::note_reminders::NoteReminderClaim {
                        target: crate::note_reminders::ReminderTarget::Note,
                        account_id: self.account.to_owned(),
                        item_id: id,
                        delivery_id,
                        claimed_at_ms,
                    });
                    if claims.len() == 48 {
                        break;
                    }
                    continue;
                }
                if !crate::note_reminders::is_due(&reminder, now_ms, zone)? {
                    continue;
                }
                tx.execute(
                    "DELETE FROM personal_note_reminder_deliveries WHERE account_id=?1 AND note_id=?2",
                    params![self.account, id],
                )?;
                tx.execute(
                    "INSERT INTO personal_note_reminder_deliveries(account_id,note_id,schedule_json,claimed_at_ms)
                     VALUES(?1,?2,?3,?4)",
                    params![self.account, id, schedule_json, now_ms],
                )?;
                claims.push(crate::note_reminders::NoteReminderClaim {
                    target: crate::note_reminders::ReminderTarget::Note,
                    account_id: self.account.to_owned(),
                    item_id: id,
                    delivery_id: tx.last_insert_rowid(),
                    claimed_at_ms: now_ms,
                });
                if claims.len() == 48 {
                    break;
                }
            }
        }
        tx.commit()?;
        Ok(claims)
    }

    /// Acknowledge only after display succeeds. A crash before acknowledgement may repeat display.
    /// A delayed acknowledgement skips missed periods relative to actual delivery, not claim time.
    pub fn acknowledge_reminder(
        &self,
        claim: &crate::note_reminders::NoteReminderClaim,
        now_ms: i64,
    ) -> Result<bool> {
        if claim.target != crate::note_reminders::ReminderTarget::Note
            || claim.account_id != self.account
            || now_ms < 0
            || !self.conn.is_autocommit()
        {
            bail!("Không thể xác nhận lịch nhắc của tài khoản hoặc giao dịch này");
        }
        let changed = self.conn.execute(
            "UPDATE personal_note_reminder_deliveries SET acknowledged_at_ms=?5
             WHERE account_id=?1 AND note_id=?2 AND id=?3 AND claimed_at_ms=?4
             AND acknowledged_at_ms IS NULL AND EXISTS (
                 SELECT 1 FROM personal_notes n WHERE n.account_id=?1 AND n.id=?2
                 AND n.deleted_at_ms IS NULL AND n.reminder_json=schedule_json)",
            params![
                self.account,
                claim.item_id,
                claim.delivery_id,
                claim.claimed_at_ms,
                now_ms.max(claim.claimed_at_ms)
            ],
        )?;
        Ok(changed == 1)
    }

    /// The sources of the notes around note `id`, from the nearest outwards.
    fn inherited_sources(&self, id: i64) -> Result<Vec<MessageSource>> {
        const AROUND: &str = "WITH RECURSIVE around(id,parent_id) AS (
             SELECT id,parent_id FROM personal_notes WHERE account_id=?1 AND id=?2
             UNION SELECT n.id,n.parent_id FROM personal_notes n JOIN around ON n.id=around.parent_id
             WHERE n.account_id=?1)";
        let mut stmt = self.conn.prepare(&format!(
            "{AROUND} SELECT source_json,blocks_json FROM personal_notes n JOIN around ON n.id=around.id
             WHERE n.account_id=?1 AND n.id<>?2"
        ))?;
        let rows = stmt.query_map(params![self.account, id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut sources = Vec::new();
        for row in rows {
            let (source, blocks): (Option<String>, Option<String>) = row?;
            sources.extend(source.as_deref().map(serde_json::from_str::<MessageSource>).transpose()?);
            let blocks: Vec<NoteBlock> = blocks.and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
            sources.extend(blocks.into_iter().filter_map(|block| block.source));
        }
        let mut stmt = self.conn.prepare(&format!(
            "{AROUND} SELECT payload_json FROM personal_note_attachments a JOIN around ON a.note_id=around.id
             WHERE a.account_id=?1 AND a.note_id<>?2"
        ))?;
        for payload in stmt.query_map(params![self.account, id], |r| r.get::<_, String>(0))? {
            sources.extend(serde_json::from_str::<NoteAttachment>(&payload?)?.source().cloned());
        }
        Ok(sources)
    }

    /// Read fresh content only for a still-pending delivery of this account and schedule.
    pub fn load_reminder_delivery(
        &self,
        claim: &crate::note_reminders::NoteReminderClaim,
    ) -> Result<Option<PersonalNote>> {
        if claim.target != crate::note_reminders::ReminderTarget::Note
            || claim.account_id != self.account
            || !self.conn.is_autocommit()
        {
            bail!("Không thể mở lịch nhắc của tài khoản hoặc giao dịch này");
        }
        let tx = self.conn.unchecked_transaction()?;
        let pending: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM personal_note_reminder_deliveries d
             JOIN personal_notes n ON n.account_id=d.account_id AND n.id=d.note_id
             WHERE d.account_id=?1 AND d.note_id=?2 AND d.id=?3 AND d.claimed_at_ms=?4
             AND d.acknowledged_at_ms IS NULL AND n.deleted_at_ms IS NULL
             AND n.reminder_json=d.schedule_json)",
            params![
                self.account,
                claim.item_id,
                claim.delivery_id,
                claim.claimed_at_ms
            ],
            |r| r.get(0),
        )?;
        let note = if pending {
            PersonalNotes::new(&tx, self.account)?.load_snapshot(claim.item_id)?
        } else {
            None
        };
        tx.commit()?;
        Ok(note)
    }

    pub(crate) fn account(&self) -> &str {
        self.account
    }

    /// Include archived and trashed notes: both still own their local copies.
    pub fn local_copy_paths(&self) -> Result<std::collections::HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT payload_json FROM personal_note_attachments WHERE account_id=?1")?;
        let payloads = stmt.query_map([self.account], |row| row.get::<_, String>(0))?;
        let mut paths = std::collections::HashSet::new();
        for payload in payloads {
            let attachment: NoteAttachment = serde_json::from_str(&payload?)?;
            validate_attachment(&attachment)?;
            if let NoteAttachment::LocalCopy { relative_path, .. } = attachment {
                paths.insert(relative_path);
            }
        }
        paths.extend(crate::personal_tasks::local_copy_paths(
            self.conn,
            self.account,
        )?);
        Ok(paths)
    }

    pub(crate) fn is_autocommit(&self) -> bool {
        self.conn.is_autocommit()
    }

    pub fn new(conn: &'a Connection, account: &'a str) -> Result<Self> {
        validate_account(account)?;
        Ok(Self { conn, account })
    }

    /// Return a committed snapshot; leave the caller's draft untouched on every error.
    pub fn save(&self, draft: &PersonalNote, now_ms: i64) -> Result<PersonalNote> {
        if draft.account_id != self.account {
            bail!("Bản nháp thuộc tài khoản khác");
        }
        if now_ms < 0 || draft.deleted_at_ms.is_some_and(|t| t < 0) {
            bail!("Thời gian ghi chú không hợp lệ");
        }
        if let Some(source) = &draft.source {
            validate_source(source)?;
        }
        for attachment in &draft.attachments {
            validate_attachment(attachment)?;
        }
        let mut note = draft.clone();
        note.blocks = note.content_blocks();
        note_blocks::validate(&note.blocks)?;
        if note.deleted_at_ms.is_some() {
            note.reminder = None;
        }
        if note
            .reminder
            .as_ref()
            .is_some_and(|r| r.due_at_ms < 0 || r.last_delivered_at_ms.is_some_and(|t| t < 0))
        {
            bail!("Thời gian nhắc không hợp lệ");
        }
        note.revision = note
            .revision
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Phiên bản ghi chú không hợp lệ"))?;
        if note.revision <= 0 || (note.id.is_none() && draft.revision != 0) {
            bail!("Phiên bản ghi chú không hợp lệ");
        }
        let tx = self.conn.unchecked_transaction()?;
        if let Some(parent) = note.parent_id {
            if !check_parent(&tx, self.account, note.id, parent)? {
                note.parent_id = None;
            }
        }
        let blocks_json = serde_json::to_string(&note.blocks)?;
        let mut was_deleted = None;
        if let Some(id) = note.id {
            let created: Option<(i64, i64, Option<i64>)> = tx
                .query_row(
                    "SELECT created_at_ms,updated_at_ms,deleted_at_ms FROM personal_notes
                 WHERE account_id=?1 AND id=?2 AND revision=?3",
                    params![self.account, id, draft.revision],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((created, updated, deleted)) = created else {
                bail!("Ghi chú đã thay đổi hoặc không còn tồn tại. Hãy tải lại trước khi lưu");
            };
            note.created_at_ms = created;
            note.updated_at_ms = now_ms.max(updated);
            was_deleted = deleted;
            tx.execute(
                "UPDATE personal_notes SET revision=?3,title=?4,body=?5,
                checklist_json=?6,color_json=?7,pinned=?8,archived=?9,deleted_at_ms=?10,
                updated_at_ms=?11,reminder_json=?12,source_json=?13,blocks_json=?14,parent_id=?15
                WHERE account_id=?1 AND id=?2",
                params![
                    self.account,
                    id,
                    note.revision,
                    note.title,
                    note.body,
                    serde_json::to_string(&note.checklist)?,
                    serde_json::to_string(&note.color)?,
                    note.pinned,
                    note.archived,
                    note.deleted_at_ms,
                    note.updated_at_ms,
                    note.reminder
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?,
                    note.source
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?,
                    blocks_json,
                    note.parent_id
                ],
            )?;
        } else {
            note.created_at_ms = now_ms;
            note.updated_at_ms = now_ms;
            tx.execute("INSERT INTO personal_notes(account_id,revision,title,body,checklist_json,
                color_json,pinned,archived,deleted_at_ms,created_at_ms,updated_at_ms,reminder_json,source_json,
                blocks_json,parent_id)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10,?11,?12,?13,?14)",
                params![self.account,note.revision,note.title,note.body,
                    serde_json::to_string(&note.checklist)?,serde_json::to_string(&note.color)?,
                    note.pinned,note.archived,note.deleted_at_ms,now_ms,
                    note.reminder.as_ref().map(serde_json::to_string).transpose()?,
                    note.source.as_ref().map(serde_json::to_string).transpose()?,
                    blocks_json, note.parent_id])?;
            note.id = Some(tx.last_insert_rowid());
        }
        let id = note.id.ok_or_else(|| anyhow::anyhow!("Thiếu mã ghi chú"))?;
        follow_parent_trash(&tx, self.account, id, was_deleted, note.deleted_at_ms)?;
        tx.execute(
            "DELETE FROM personal_note_reminder_deliveries
             WHERE account_id=?1 AND note_id=?2 AND schedule_json IS NOT ?3",
            params![
                self.account,
                id,
                note.reminder
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?
            ],
        )?;
        tx.execute(
            "DELETE FROM personal_note_attachments WHERE account_id=?1 AND note_id=?2",
            params![self.account, id],
        )?;
        for (position, attachment) in note.attachments.iter().enumerate() {
            tx.execute(
                "INSERT INTO personal_note_attachments(account_id,note_id,position,payload_json)
                VALUES(?1,?2,?3,?4)",
                params![
                    self.account,
                    id,
                    position as i64,
                    serde_json::to_string(attachment)?
                ],
            )?;
        }
        let labels = Labels::new(&tx, self.account)?;
        labels.clear_links(LabelTarget::Note, &id.to_string())?;
        note.label_ids.sort_unstable();
        note.label_ids.dedup();
        for label in &note.label_ids {
            labels.set_link(LabelTarget::Note, &id.to_string(), *label, true)?;
        }
        tx.commit()?;
        Ok(note)
    }

    pub fn load(&self, id: i64) -> Result<Option<PersonalNote>> {
        let tx = self.conn.unchecked_transaction()?;
        let note = PersonalNotes::new(&tx, self.account)?.load_snapshot(id)?;
        tx.commit()?;
        Ok(note)
    }

    fn load_snapshot(&self, id: i64) -> Result<Option<PersonalNote>> {
        let row = self.conn.query_row(
            "SELECT revision,title,body,checklist_json,color_json,pinned,archived,deleted_at_ms,
             created_at_ms,updated_at_ms,reminder_json,source_json,blocks_json,parent_id FROM personal_notes
             WHERE account_id=?1 AND id=?2", params![self.account,id], |r| {
                Ok(((r.get::<_,i64>(0)?, r.get::<_,String>(1)?,r.get::<_,String>(2)?,
                    r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,bool>(5)?,r.get::<_,bool>(6)?,
                    r.get::<_,Option<i64>>(7)?,r.get::<_,i64>(8)?,r.get::<_,i64>(9)?,
                    r.get::<_,Option<String>>(10)?,r.get::<_,Option<String>>(11)?),
                    (r.get::<_,Option<String>>(12)?, r.get::<_,Option<i64>>(13)?)))
            }).optional()?;
        let Some(((
            revision,
            title,
            body,
            checklist,
            color,
            pinned,
            archived,
            deleted_at_ms,
            created_at_ms,
            updated_at_ms,
            reminder,
            source,
        ), (blocks_json, parent_id))) = row
        else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare(
            "SELECT payload_json FROM personal_note_attachments
            WHERE account_id=?1 AND note_id=?2 ORDER BY position",
        )?;
        let payloads = stmt
            .query_map(params![self.account, id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let attachments = payloads
            .iter()
            .map(|p| serde_json::from_str(p))
            .collect::<serde_json::Result<Vec<_>>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT label_id FROM shared_label_links
            WHERE account_id=?1 AND target_kind='note' AND target_id=?2 ORDER BY label_id",
        )?;
        let label_ids = stmt
            .query_map(params![self.account, id.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(PersonalNote {
            account_id: self.account.to_owned(),
            id: Some(id),
            revision,
            title,
            body,
            checklist: serde_json::from_str(&checklist)?,
            color: serde_json::from_str(&color)?,
            pinned,
            archived,
            deleted_at_ms,
            created_at_ms,
            updated_at_ms,
            reminder: reminder.as_deref().map(serde_json::from_str).transpose()?,
            source: source.as_deref().map(serde_json::from_str).transpose()?,
            attachments,
            label_ids,
            blocks: Vec::new(),
            parent_id,
            inherited: if parent_id.is_some() { self.inherited_sources(id)? } else { Vec::new() },
        })
        .map(|mut note| {
            let stored: Vec<NoteBlock> = blocks_json.as_deref().and_then(|json| serde_json::from_str(json).ok()).unwrap_or_default();
            note.blocks = note_blocks::reconcile(&stored, &note.body, &note.checklist);
            note
        }))
    }

    pub fn list(
        &self,
        view: NoteView,
        query: &str,
        selected_labels: &[i64],
    ) -> Result<Vec<PersonalNote>> {
        let tx = self.conn.unchecked_transaction()?;
        let notes =
            PersonalNotes::new(&tx, self.account)?.list_snapshot(view, query, selected_labels)?;
        tx.commit()?;
        Ok(notes)
    }

    fn list_snapshot(
        &self,
        view: NoteView,
        query: &str,
        selected_labels: &[i64],
    ) -> Result<Vec<PersonalNote>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM personal_notes WHERE account_id=?1
            AND ((?2=2 AND deleted_at_ms IS NOT NULL) OR
                (?2!=2 AND deleted_at_ms IS NULL AND archived=?2))
            ORDER BY pinned DESC,COALESCE(sort_key,updated_at_ms) DESC,id DESC",
        )?;
        let view = match view {
            NoteView::All => 0,
            NoteView::Archive => 1,
            NoteView::Trash => 2,
        };
        let ids = stmt
            .query_map(params![self.account, view], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let query = query.trim().to_lowercase();
        let mut notes = Vec::new();
        for id in ids {
            if let Some(note) = self.load_snapshot(id)? {
                if labels::matches_any(&note.label_ids, selected_labels)
                    && (query.is_empty()
                        || note.title.to_lowercase().contains(&query)
                        || note.body.to_lowercase().contains(&query))
                {
                    notes.push(note);
                }
            }
        }
        Ok(notes)
    }

    /// Store a manual order for one board group, top first. Keys start at the highest key
    /// already in the group so the group keeps its place relative to unsorted notes. The
    /// content revision is untouched: an open draft of one of these notes stays valid.
    pub fn set_order(&self, ids_top_first: &[i64]) -> Result<()> {
        if ids_top_first.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut base = f64::MIN;
        for id in ids_top_first {
            let key: Option<f64> = tx
                .query_row(
                    "SELECT COALESCE(sort_key,CAST(updated_at_ms AS REAL)) FROM personal_notes
                     WHERE account_id=?1 AND id=?2",
                    params![self.account, id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(key) = key else {
                bail!("Ghi chú đã thay đổi hoặc không còn tồn tại. Hãy tải lại rồi sắp xếp");
            };
            base = base.max(key);
        }
        for (id, key) in ids_top_first
            .iter()
            .zip(crate::note_filter::renumbered(base, ids_top_first.len()))
        {
            tx.execute(
                "UPDATE personal_notes SET sort_key=?3 WHERE account_id=?1 AND id=?2",
                params![self.account, id, key],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Notes pinned to the desktop, oldest first; trashed notes are left out.
    pub fn stickies(&self) -> Result<Vec<StickyPlacement>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.note_id,s.x,s.y,s.width,s.height,s.on_top FROM personal_note_stickies s
             JOIN personal_notes n ON n.account_id=s.account_id AND n.id=s.note_id
             WHERE s.account_id=?1 AND n.deleted_at_ms IS NULL ORDER BY s.rowid",
        )?;
        let rows = stmt
            .query_map(params![self.account], |r| {
                Ok(StickyPlacement {
                    note_id: r.get(0)?,
                    x: r.get::<_, f64>(1)? as f32,
                    y: r.get::<_, f64>(2)? as f32,
                    width: r.get::<_, f64>(3)? as f32,
                    height: r.get::<_, f64>(4)? as f32,
                    on_top: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().map(StickyPlacement::sanitized).collect())
    }

    /// Pin a note to the desktop or move/resize it.
    pub fn save_sticky(&self, placement: StickyPlacement) -> Result<()> {
        let p = placement.sanitized();
        self.conn.execute(
            "INSERT INTO personal_note_stickies(account_id,note_id,x,y,width,height,on_top)
             SELECT ?1,?2,?3,?4,?5,?6,?7 WHERE EXISTS(
                SELECT 1 FROM personal_notes WHERE account_id=?1 AND id=?2 AND deleted_at_ms IS NULL)
             ON CONFLICT(account_id,note_id) DO UPDATE SET
                x=excluded.x,y=excluded.y,width=excluded.width,height=excluded.height,
                on_top=excluded.on_top",
            params![
                self.account,
                p.note_id,
                p.x as f64,
                p.y as f64,
                p.width as f64,
                p.height as f64,
                p.on_top
            ],
        )?;
        Ok(())
    }

    pub fn remove_sticky(&self, note_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM personal_note_stickies WHERE account_id=?1 AND note_id=?2",
            params![self.account, note_id],
        )?;
        Ok(())
    }

    /// The UI must confirm first. Only a trashed, unchanged note can be removed.
    pub fn delete_permanently(&self, id: i64, revision: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "DELETE FROM personal_notes WHERE account_id=?1 AND id=?2
            AND revision=?3 AND deleted_at_ms IS NOT NULL",
            params![self.account, id, revision],
        )?;
        if changed != 1 {
            bail!("Ghi chú đã thay đổi hoặc chưa nằm trong thùng rác");
        }
        tx.execute(
            "DELETE FROM personal_note_reminder_deliveries WHERE account_id=?1 AND note_id=?2",
            params![self.account, id],
        )?;
        tx.execute(
            "DELETE FROM personal_note_attachments WHERE account_id=?1 AND note_id=?2",
            params![self.account, id],
        )?;
        tx.execute(
            "DELETE FROM personal_note_stickies WHERE account_id=?1 AND note_id=?2",
            params![self.account, id],
        )?;
        Labels::new(&tx, self.account)?.clear_links(LabelTarget::Note, &id.to_string())?;
        tx.execute(
            "UPDATE personal_notes SET parent_id=NULL WHERE account_id=?1 AND parent_id=?2",
            params![self.account, id],
        )?;
        tx.commit()?;
        Ok(())
    }
}

/// A note may be a subpage of another note of the same account, never of itself or of one
/// of its own subpages. `false` when the parent is gone: the note then becomes a top page.
fn check_parent(conn: &Connection, account: &str, id: Option<i64>, parent: i64) -> Result<bool> {
    let mut current = Some(parent);
    let mut steps = 0;
    while let Some(at) = current {
        if Some(at) == id {
            bail!("Không thể đặt ghi chú làm trang con của chính nó.");
        }
        let row: Option<Option<i64>> = conn
            .query_row(
                "SELECT parent_id FROM personal_notes WHERE account_id=?1 AND id=?2",
                params![account, at],
                |r| r.get(0),
            )
            .optional()?;
        let Some(next) = row else {
            return Ok(false);
        };
        current = next;
        steps += 1;
        if steps > 64 {
            bail!("Cây trang quá sâu.");
        }
    }
    Ok(true)
}

/// Subpages go to the trash with their page and come back with it (those trashed at the same
/// moment). Their reminders end like the page's.
fn follow_parent_trash(conn: &Connection, account: &str, id: i64, before: Option<i64>, after: Option<i64>) -> Result<()> {
    const SUBPAGES: &str = "WITH RECURSIVE sub(id) AS (
            SELECT id FROM personal_notes WHERE account_id=?1 AND parent_id=?2
            UNION SELECT n.id FROM personal_notes n JOIN sub ON n.parent_id=sub.id WHERE n.account_id=?1)";
    match (before, after) {
        (None, Some(at)) => {
            conn.execute(
                &format!("{SUBPAGES} DELETE FROM personal_note_reminder_deliveries
                    WHERE account_id=?1 AND note_id IN sub AND ?3 IS NOT NULL"),
                params![account, id, at],
            )?;
            conn.execute(
                &format!("{SUBPAGES} UPDATE personal_notes SET deleted_at_ms=?3, reminder_json=NULL,
                    revision=revision+1 WHERE account_id=?1 AND id IN sub AND deleted_at_ms IS NULL"),
                params![account, id, at],
            )?;
        }
        (Some(at), None) => {
            conn.execute(
                &format!("{SUBPAGES} UPDATE personal_notes SET deleted_at_ms=NULL, revision=revision+1
                    WHERE account_id=?1 AND id IN sub AND deleted_at_ms=?3"),
                params![account, id, at],
            )?;
        }
        _ => {}
    }
    Ok(())
}
