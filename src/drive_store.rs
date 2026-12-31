//! Chat files kept on Google Drive: which messages have one, what is already there, and the
//! encrypted form a file is stored in.
//!
//! Each file is stored once per content, under a random name, sealed on this machine with the
//! account's archive key by the same format as the backup file. The key travels inside the
//! password-protected backup and is sealed with the other backup settings here, so a file never
//! asks for a password. Lookups go by the Drive file id in this catalogue, which is part of the
//! message database and therefore of every backup.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{bail, Context, Result};
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::drive_backup::Drive;
use crate::local_backup::{new_archive_file, OpenReader, SealWriter, WRONG_PASSWORD};

/// Extension of a stored file.
pub const FILE_EXTENSION: &str = "1807file";
/// The archive key is 256 random bits, so it needs no stretching; this is the least the format
/// accepts.
const KEY_ITERATIONS: u32 = 10_000;
const PLAIN: u8 = 0;
const ZSTD: u8 = 1;
/// Tries before a file that cannot be read any more is given up.
const MAX_ATTEMPTS: i64 = 6;

/// SQL for the kind of file a message carries, `NULL` when it has none; the argument is the prefix
/// of its columns. The type says it for a message from a Zalo backup. One that came in or went out
/// live is stored as `chat.text`, and is known by the label of its link, as in the chat.
macro_rules! file_kind {
    ($row:literal) => {
        concat!(
            "CASE WHEN ", $row, "msg_type IN ('chat.undo', 'undo', 'chat.delete', 'chat.sticker') THEN NULL
                WHEN ", $row, "msg_type IN ('chat.photo', 'photo') THEN 'photo'
                WHEN ", $row, "msg_type IN ('chat.video', 'chat.video.msg', 'chat.video.live.msg', 'video') THEN 'video'
                WHEN ", $row, "msg_type IN ('chat.voice', 'voice') THEN 'voice'
                WHEN ", $row, "msg_type IN ('chat.file', 'share.file', 'file') THEN 'document'
                WHEN json_valid(", $row, "raw_json) THEN CASE json_extract(", $row, "raw_json, '$.link_src')
                    WHEN 'Hình ảnh Zalo' THEN 'photo' WHEN 'Video Zalo' THEN 'video'
                    WHEN 'Thoại Zalo' THEN 'voice' WHEN 'Tập tin Zalo' THEN 'document'
                    ELSE CASE WHEN COALESCE(json_extract(", $row, "raw_json, '$.link_url'), '') = '' THEN NULL
                        WHEN ", $row, "text LIKE '[Hình ảnh]%' THEN 'photo' WHEN ", $row, "text LIKE '[Video]%' THEN 'video'
                        WHEN ", $row, "text LIKE '[Tin nhắn thoại]%' THEN 'voice'
                        WHEN ", $row, "text LIKE '[Tập tin]%' THEN 'document' END END END"
        )
    };
}

/// List the file of the message `NEW`, unless it is listed already. The condition is not left to
/// `OR IGNORE` alone: the conflict clause of the statement that fired the trigger goes first.
macro_rules! list_new_file {
    () => {
        concat!(
            "INSERT OR IGNORE INTO drive_items(msg_id, thread_id, kind, ts)
             SELECT NEW.msg_id, NEW.thread_id, ", file_kind!("NEW."), ", COALESCE(NEW.ts, 0)
             WHERE ", file_kind!("NEW."), " IS NOT NULL
               AND NOT EXISTS(SELECT 1 FROM drive_items WHERE msg_id = NEW.msg_id);"
        )
    };
}

/// Schema step 18. Messages that carry a file are listed by trigger, so a file is known from the
/// moment its message is stored. `forced` is 1 when the user asked for the file and 2 when they asked
/// for its conversation, which still leaves large files out. `state` is 0 waiting, 1 stored, 2 given up, 3 recalled or
/// vanished. A stored file stays listed when its message row goes, so a history that is loaded
/// again finds it.
pub(crate) const SCHEMA: &str = concat!(
    r#"
    CREATE TABLE IF NOT EXISTS drive_files (
        hash TEXT PRIMARY KEY,
        drive_id TEXT NOT NULL,
        bytes INTEGER NOT NULL,
        stored_bytes INTEGER NOT NULL,
        uploaded_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS drive_items (
        msg_id TEXT PRIMARY KEY,
        thread_id TEXT NOT NULL,
        kind TEXT NOT NULL,
        ts INTEGER NOT NULL,
        bytes INTEGER,
        state INTEGER NOT NULL DEFAULT 0,
        hash TEXT,
        forced INTEGER NOT NULL DEFAULT 0,
        attempts INTEGER NOT NULL DEFAULT 0,
        next_try INTEGER NOT NULL DEFAULT 0,
        error TEXT NOT NULL DEFAULT ''
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS idx_drive_items_waiting ON drive_items(thread_id, ts) WHERE state = 0;
    CREATE INDEX IF NOT EXISTS idx_drive_items_hash ON drive_items(hash) WHERE hash IS NOT NULL;
    CREATE TABLE IF NOT EXISTS drive_threads (
        thread_id TEXT PRIMARY KEY,
        choice TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS drive_sources (
        key TEXT PRIMARY KEY,
        path TEXT NOT NULL,
        bytes INTEGER NOT NULL,
        modified INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TRIGGER IF NOT EXISTS drive_items_added AFTER INSERT ON messages
    BEGIN
        "#, list_new_file!(), r#"
    END;
    CREATE TRIGGER IF NOT EXISTS drive_items_typed AFTER UPDATE OF msg_type, raw_json, text ON messages
    BEGIN
        "#, list_new_file!(), r#"
    END;
    CREATE TRIGGER IF NOT EXISTS drive_items_follow_id
    AFTER UPDATE OF msg_id ON messages WHEN OLD.msg_id != NEW.msg_id
    BEGIN
        UPDATE OR REPLACE drive_items SET msg_id = NEW.msg_id WHERE msg_id = OLD.msg_id;
    END;
    CREATE TRIGGER IF NOT EXISTS drive_items_removed AFTER DELETE ON messages
    BEGIN
        DELETE FROM drive_items WHERE msg_id = OLD.msg_id AND state != 1;
    END;
    CREATE TRIGGER IF NOT EXISTS drive_items_recalled
    AFTER UPDATE OF raw_json, msg_type, text ON messages
    WHEN NEW.raw_json = '{"vanished":true}'
        OR (NEW.is_outgoing = 1 AND (NEW.msg_type IN ('chat.undo', 'undo')
            OR TRIM(NEW.text) = '[Tin nhắn đã thu hồi]'))
    BEGIN
        UPDATE drive_items SET state = 3 WHERE msg_id = NEW.msg_id;
    END;
"#
);

/// Schema step 20: the triggers of step 18 knew a file by the message type alone, but a message
/// that is sent or received live is stored as `chat.text`.
pub(crate) const DROP_LISTING_TRIGGERS: &str =
    "DROP TRIGGER IF EXISTS drive_items_added; DROP TRIGGER IF EXISTS drive_items_typed;";

/// List the files of the messages stored before the triggers existed.
pub(crate) const LIST_EXISTING: &str = concat!(
    "INSERT OR IGNORE INTO drive_items(msg_id, thread_id, kind, ts)
     SELECT msg_id, thread_id, kind, ts FROM (
         SELECT msg_id, thread_id, ", file_kind!(""), " AS kind, COALESCE(ts, 0) AS ts FROM messages
         WHERE COALESCE(raw_json, '') != '{\"vanished\":true}')
     WHERE kind IS NOT NULL;"
);

/// Schema step 22. Files refused because of a host that has since been recognised wait again.
pub(crate) const RETRY_KNOWN_HOST: &str = "UPDATE drive_items SET state = 0, attempts = 0, next_try = 0, error = ''
     WHERE state IN (0, 2) AND (error LIKE '%.flchat.vn)%' OR error LIKE '%.pchat.vn)%'
         OR error LIKE '%.mdchat.me)%' OR error LIKE '%.dlfl.info)%');";

/// Kind of a stored file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Photo,
    Video,
    Document,
    Voice,
}

impl Kind {
    pub(crate) fn parse(name: &str) -> Self {
        match name {
            "photo" => Self::Photo,
            "video" => Self::Video,
            "voice" => Self::Voice,
            _ => Self::Document,
        }
    }
}

/// Drive holds files that this machine has no key for.
pub const OTHER_MACHINE: &str = "Tài khoản này đã có kho tệp từ máy khác. Hãy khôi phục bản sao lưu của máy đó, hoặc bắt đầu kho mới";

const OTHER_ACCOUNT: &str = "Kho tệp đang nằm trong Google Drive của";

/// Whether [`FileStore::enable`] refused because of files this machine cannot use.
#[must_use]
pub fn is_refusal(reason: &str) -> bool {
    reason == OTHER_MACHINE || reason.starts_with(OTHER_ACCOUNT)
}

/// When files go up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum When {
    #[default]
    Now,
    Daily,
    Manual,
}

/// What happens to a file above [`FileStore::large_mb`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Large {
    #[default]
    Ask,
    Always,
    Skip,
}

/// How long a copy stays on this machine after it was last opened, once the file is on Drive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keep {
    /// Only long enough to be used.
    Now,
    Week,
    #[default]
    Month,
    Forever,
}

impl Keep {
    /// Seconds, `None` for no end.
    #[must_use]
    pub fn secs(self) -> Option<i64> {
        const DAY: i64 = 24 * 60 * 60;
        match self {
            Self::Now => Some(60 * 60),
            Self::Week => Some(7 * DAY),
            Self::Month => Some(30 * DAY),
            Self::Forever => None,
        }
    }
}

/// Settings of the file store of one account, kept sealed with the backup settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileStore {
    pub enabled: bool,
    pub photos: bool,
    pub videos: bool,
    pub documents: bool,
    pub voices: bool,
    pub when: When,
    pub large: Large,
    pub large_mb: u32,
    pub priority: Rule,
    pub other: Rule,
    pub keep: Keep,
    /// Google account the files are in.
    pub account: String,
    /// Unix seconds of the last complete daily run.
    pub last_run: i64,
    /// Files of messages from this time on (Unix milliseconds) go up by themselves; older ones
    /// only from a conversation set to always, or when asked for.
    pub since_ms: i64,
    /// Archive keys: the first seals new files, all of them open stored ones.
    keys: Vec<Key>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Key(#[serde(with = "crate::auto_backup::secret")] Zeroizing<String>);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(..)")
    }
}

impl Default for FileStore {
    fn default() -> Self {
        Self {
            enabled: false,
            photos: true,
            videos: true,
            documents: true,
            voices: true,
            when: When::Now,
            large: Large::Ask,
            large_mb: 100,
            priority: Rule::Auto,
            other: Rule::Ask,
            keep: Keep::Month,
            account: String::new(),
            last_run: 0,
            since_ms: 0,
            keys: Vec::new(),
        }
    }
}

impl FileStore {
    #[must_use]
    pub fn has_key(&self) -> bool {
        !self.keys.is_empty()
    }

    /// The settings alone, for the interface.
    #[must_use]
    pub fn without_keys(&self) -> Self {
        Self { keys: Vec::new(), ..self.clone() }
    }

    /// Turn the store on in the Google account `account`. `on_drive` tells whether Drive already holds files of the account: they
    /// were sealed with a key this machine does not have, and a second key would split the store.
    ///
    /// # Errors
    /// Returns an error when a backup must be restored first, or no key can be made.
    pub fn enable(&mut self, account: &str, on_drive: bool, now_ms: i64) -> Result<()> {
        if self.keys.is_empty() {
            if on_drive {
                bail!(OTHER_MACHINE);
            }
            let mut raw = Zeroizing::new([0u8; 32]);
            getrandom::fill(raw.as_mut()).map_err(|_| anyhow::anyhow!("Không tạo được số ngẫu nhiên"))?;
            let text = base64::engine::general_purpose::STANDARD_NO_PAD.encode(raw.as_ref());
            self.keys.push(Key(Zeroizing::new(text)));
        }
        if self.account.is_empty() {
            account.clone_into(&mut self.account);
        }
        if self.account != account {
            bail!("{OTHER_ACCOUNT} {}. Hãy kết nối lại tài khoản đó, hoặc bắt đầu kho mới", self.account);
        }
        if !self.enabled {
            self.enabled = true;
            self.since_ms = now_ms;
        }
        Ok(())
    }

    /// Begin an empty store: older files stay on Drive but this account no longer uses them.
    /// [`forget_stored`] does the same in the catalogue.
    pub fn start_over(&mut self) {
        self.account.clear();
        self.enabled = false;
        self.keys.clear();
    }

    /// Whether a file of this size waits for the user.
    #[must_use]
    pub fn is_large(&self, bytes: u64) -> bool {
        self.large != Large::Always && bytes > self.limit()
    }

    /// Largest file that goes up by itself.
    #[must_use]
    pub fn limit(&self) -> u64 {
        match self.large {
            Large::Always => i64::MAX.unsigned_abs(),
            Large::Ask | Large::Skip => u64::from(self.large_mb) * 1024 * 1024,
        }
    }

    /// Take over what a restored backup knows. A machine without a store takes its settings as
    /// well; the keys of both are kept, those of this machine first.
    pub fn adopt(&mut self, restored: Self) {
        if self.keys.is_empty() {
            *self = restored;
            return;
        }
        for key in restored.keys {
            if !self.keys.iter().any(|own| crate::app_lock::constant_time_eq(own.0.as_bytes(), key.0.as_bytes())) {
                self.keys.push(key);
            }
        }
    }

    pub fn set_wanted(&mut self, kind: Kind, on: bool) {
        *match kind {
            Kind::Photo => &mut self.photos,
            Kind::Video => &mut self.videos,
            Kind::Document => &mut self.documents,
            Kind::Voice => &mut self.voices,
        } = on;
    }

    #[must_use]
    pub fn wants(&self, kind: Kind) -> bool {
        match kind {
            Kind::Photo => self.photos,
            Kind::Video => self.videos,
            Kind::Document => self.documents,
            Kind::Voice => self.voices,
        }
    }
}

/// The user's answer for one conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Always,
    Never,
    /// Asked and put off: the conversation follows its inbox tab and is not asked again.
    Later,
}

/// What the conversations of one inbox tab do without a choice of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rule {
    Auto,
    Ask,
    Never,
}

/// What the files of a conversation do by themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Everything, files from before the store was turned on included.
    All,
    /// Files from the time the store was turned on.
    New,
    Ask,
    Never,
}

/// Which conversations are in the tab "Khác", as far as the app knows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inbox {
    pub uin: String,
    /// The two tabs are on.
    pub split: bool,
    /// The list came from the server; before that a conversation may still turn out to be in "Khác".
    pub known: bool,
    /// Canonical ids, as in [`crate::chat::canonical_archived_thread_id`].
    pub other: std::collections::HashSet<String>,
}

impl Inbox {
    /// Scope of a conversation: the user's choice, else its tab. Without the two tabs, one-to-one
    /// chats follow the rule of "Ưu tiên" and groups that of "Khác".
    #[must_use]
    pub fn scope(&self, store: &FileStore, choice: Option<Choice>, thread_id: &str, is_group: bool) -> Scope {
        let in_other = if self.split {
            crate::chat::is_thread_archived_in_set(thread_id, is_group, &self.other)
        } else {
            is_group
        };
        match choice {
            Some(Choice::Always) => Scope::All,
            Some(Choice::Never) => Scope::Never,
            _ => match if in_other { store.other } else { store.priority } {
                Rule::Auto if self.split && !self.known => Scope::Ask,
                Rule::Auto => Scope::New,
                Rule::Ask => Scope::Ask,
                Rule::Never => Scope::Never,
            },
        }
    }
}

/// Store or clear the choice of a conversation.
///
/// # Errors
/// Returns the SQLite error.
pub fn set_choice(conn: &Connection, thread_id: &str, choice: Option<Choice>) -> Result<()> {
    match choice {
        None => conn.execute("DELETE FROM drive_threads WHERE thread_id = ?1", [thread_id])?,
        Some(choice) => conn.execute(
            "INSERT OR REPLACE INTO drive_threads(thread_id, choice) VALUES (?1, ?2)",
            params![thread_id, match choice {
                Choice::Always => "always",
                Choice::Never => "never",
                Choice::Later => "later",
            }],
        )?,
    };
    if choice == Some(Choice::Never) {
        conn.execute("UPDATE drive_items SET forced = 0 WHERE thread_id = ?1 AND state = 0 AND forced = 2", [thread_id])?;
    }
    Ok(())
}

/// Every conversation the user decided on.
///
/// # Errors
/// Returns the SQLite error.
pub fn choices(conn: &Connection) -> Result<std::collections::HashMap<String, Choice>> {
    let mut found = conn.prepare("SELECT thread_id, choice FROM drive_threads")?;
    let rows = found.query_map([], |r| {
        let choice = match r.get::<_, String>(1)?.as_str() {
            "always" => Choice::Always,
            "later" => Choice::Later,
            _ => Choice::Never,
        };
        Ok((r.get(0)?, choice))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// A message whose file is not on Drive yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub msg_id: String,
    pub thread_id: String,
    pub kind: Kind,
    /// Unix milliseconds of the message.
    pub ts: i64,
    /// Size, once known.
    pub bytes: Option<u64>,
    /// The user asked for this file: scope, kind and size do not hold it back.
    pub forced: bool,
}

/// The next file to upload, newest first, requested ones before all others. `scope_of` gets the
/// conversation id and whether it is a group.
///
/// # Errors
/// Returns the SQLite error.
pub fn next_item(
    conn: &Connection,
    store: &FileStore,
    now: i64,
    scope_of: &dyn Fn(&str, bool) -> Scope,
) -> Result<Option<Item>> {
    const COLUMNS: &str = "msg_id, thread_id, kind, ts, bytes, forced";
    let read = |r: &rusqlite::Row<'_>| {
        Ok(Item {
            msg_id: r.get(0)?,
            thread_id: r.get(1)?,
            kind: Kind::parse(&r.get::<_, String>(2)?),
            ts: r.get(3)?,
            bytes: r.get::<_, Option<i64>>(4)?.and_then(|n| u64::try_from(n).ok()),
            forced: r.get::<_, i64>(5)? == 1,
        })
    };
    let largest = i64::try_from(store.limit()).unwrap_or(i64::MAX);
    let asked = conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM drive_items
                 WHERE state = 0 AND (forced = 1 OR (forced = 2 AND COALESCE(bytes, 0) <= ?2)) AND next_try <= ?1
                 ORDER BY ts DESC LIMIT 1"
            ),
            [now, largest],
            read,
        )
        .optional()?;
    if asked.is_some() {
        return Ok(asked);
    }
    let mut newest = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM drive_items
         WHERE state = 0 AND thread_id = ?1 AND ts >= ?2 AND next_try <= ?3 AND COALESCE(bytes, 0) <= ?4
           AND ((kind = 'photo' AND ?5) OR (kind = 'video' AND ?6) OR (kind = 'document' AND ?7) OR (kind = 'voice' AND ?8))
         ORDER BY ts DESC LIMIT 1"
    ))?;
    let mut best: Option<Item> = None;
    for (thread, is_group) in waiting_threads(conn)? {
        let since = match scope_of(&thread, is_group) {
            Scope::All => 0,
            Scope::New => store.since_ms,
            Scope::Ask | Scope::Never => continue,
        };
        let wanted = params![thread, since, now, largest, store.photos, store.videos, store.documents, store.voices];
        let found = newest.query_row(wanted, read).optional()?;
        if let Some(found) = found.filter(|f| best.as_ref().is_none_or(|b| f.ts > b.ts)) {
            best = Some(found);
        }
    }
    Ok(best)
}

/// Remember the size of a file learned before it went up, so a large one waits for the user.
///
/// # Errors
/// Returns the SQLite error.
pub fn note_size(conn: &Connection, msg_id: &str, bytes: u64) -> Result<()> {
    let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
    conn.execute("UPDATE drive_items SET bytes = ?2 WHERE msg_id = ?1", params![msg_id, bytes])?;
    Ok(())
}

/// Upload the file of this message as soon as possible, whatever the scope says. `false` when the
/// message has no file waiting.
///
/// # Errors
/// Returns the SQLite error.
pub fn request(conn: &Connection, msg_id: &str) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE drive_items SET state = 0, forced = 1, attempts = 0, next_try = 0, error = ''
         WHERE msg_id = ?1 AND state IN (0, 2)",
        [msg_id],
    )?;
    Ok(changed > 0)
}

/// Waiting files of conversation ?1 that go up without a further question: asked for, or new
/// enough (?2), small enough (?3) and of a wanted kind (?4 to ?7).
const QUEUED: &str = "state = 0 AND thread_id = ?1 AND (forced = 1 OR (COALESCE(bytes, 0) <= ?3 AND (forced = 2 OR
    (ts >= ?2 AND ((kind = 'photo' AND ?4) OR (kind = 'video' AND ?5) OR (kind = 'document' AND ?6) OR (kind = 'voice' AND ?7))))))";

fn queued_since(store: &FileStore, scope: Scope) -> i64 {
    match scope {
        Scope::All => 0,
        Scope::New => store.since_ms,
        Scope::Ask | Scope::Never => i64::MAX,
    }
}

/// Messages of a conversation whose file goes up without a further question, and whether the user
/// asked for it.
///
/// # Errors
/// Returns the SQLite error.
pub fn queued(conn: &Connection, store: &FileStore, thread_id: &str, scope: Scope) -> Result<HashMap<String, bool>> {
    let largest = i64::try_from(store.limit()).unwrap_or(i64::MAX);
    let mut found = conn.prepare(&format!("SELECT msg_id, forced != 0 FROM drive_items WHERE {QUEUED}"))?;
    let since = queued_since(store, scope);
    let wanted = params![thread_id, since, largest, store.photos, store.videos, store.documents, store.voices];
    let rows = found.query_map(wanted, |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Upload what [`queued`] lists at the next pass, whatever the schedule says. A file that turns
/// out to be large still waits for the user.
///
/// # Errors
/// Returns the SQLite error.
pub fn request_queued(conn: &Connection, store: &FileStore, thread_id: &str, scope: Scope) -> Result<()> {
    let largest = i64::try_from(store.limit()).unwrap_or(i64::MAX);
    let since = queued_since(store, scope);
    conn.execute(
        &format!("UPDATE drive_items SET forced = CASE forced WHEN 1 THEN 1 ELSE 2 END, next_try = 0 WHERE {QUEUED}"),
        params![thread_id, since, largest, store.photos, store.videos, store.documents, store.voices],
    )?;
    Ok(())
}

/// Try every waiting file again without its pause.
///
/// # Errors
/// Returns the SQLite error.
pub fn retry_now(conn: &Connection) -> Result<()> {
    conn.execute("UPDATE drive_items SET next_try = 0 WHERE state = 0 AND next_try > 0", [])?;
    Ok(())
}

/// Record a failed try. The next one waits longer each time; after [`MAX_ATTEMPTS`] tries the
/// file is given up. `counts` is false when the file is not at fault (offline, Drive full).
///
/// # Errors
/// Returns the SQLite error.
pub fn record_failure(conn: &Connection, msg_id: &str, error: &str, now: i64, counts: bool) -> Result<()> {
    conn.execute(
        "UPDATE drive_items SET error = ?2, attempts = attempts + ?4,
             next_try = ?3 + CASE WHEN ?4 THEN 60 * (1 << (2 * MIN(attempts, 5))) ELSE 300 END,
             state = CASE WHEN attempts + ?4 >= ?5 THEN 2 ELSE state END
         WHERE msg_id = ?1 AND state = 0",
        params![msg_id, error, now, counts, MAX_ATTEMPTS],
    )?;
    Ok(())
}

/// Leave the file of a message out: the user skipped it (`error` empty) or it is gone for good.
///
/// # Errors
/// Returns the SQLite error.
pub fn give_up(conn: &Connection, msg_id: &str, error: &str) -> Result<()> {
    conn.execute(
        "UPDATE drive_items SET state = 2, forced = 0, error = ?2 WHERE msg_id = ?1 AND state = 0",
        [msg_id, error],
    )?;
    Ok(())
}

/// Forget every stored file; their messages wait again.
///
/// # Errors
/// Returns the SQLite error.
pub fn forget_stored(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "BEGIN IMMEDIATE;
         DELETE FROM drive_files;
         UPDATE drive_items SET state = 0, hash = NULL, attempts = 0, next_try = 0 WHERE state = 1;
         COMMIT;",
    )?;
    Ok(())
}

/// Stored files that only recalled or vanished messages used, as Drive id and hash.
///
/// # Errors
/// Returns the SQLite error.
pub fn unused(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut found = conn.prepare(
        "SELECT f.drive_id, f.hash FROM drive_files f
         WHERE EXISTS(SELECT 1 FROM drive_items i WHERE i.hash = f.hash AND i.state = 3)
           AND NOT EXISTS(SELECT 1 FROM drive_items i WHERE i.hash = f.hash AND i.state != 3)",
    )?;
    let rows = found.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Where the original of a message can be read again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    /// Links, best quality first; only hosts of Zalo.
    pub urls: Vec<String>,
    /// The link that opening or playing the message uses, whatever its host.
    pub link: Option<String>,
    /// The content is in this database, from a restored Zalo backup.
    pub restored: bool,
    /// The user's own copy on this machine, unchanged since it was sent or saved.
    pub local: Option<LocalSource>,
}

/// A file outside the app's folders that a message came from or was saved to. Size and time tell
/// whether it is still the same content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSource {
    pub path: std::path::PathBuf,
    pub bytes: u64,
    modified: i64,
}

impl LocalSource {
    /// The file at `path` as it is now; `None` when there is none.
    #[must_use]
    pub fn read(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
        let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(Self { path: path.to_owned(), bytes: meta.len(), modified: i64::try_from(modified.as_micros()).ok()? })
    }

    /// Copy the content to `target`; `false` when the file changed meanwhile or cannot be read.
    #[must_use]
    pub fn copy_to(&self, target: &Path) -> bool {
        let unchanged = || Self::read(&self.path).as_ref() == Some(self);
        let copy = || -> io::Result<u64> {
            let mut to = new_archive_file(target).map_err(io::Error::other)?;
            let copied = io::copy(&mut File::open(&self.path)?, &mut to)?;
            to.flush()?;
            Ok(copied)
        };
        if unchanged() && copy().is_ok_and(|copied| copied == self.bytes) && unchanged() {
            return true;
        }
        let _ = fs::remove_file(target);
        false
    }
}

/// Note that the file at `path` is the content of a message. `key` is its link, its id or its
/// client id. Files that could not be stored before are tried again soon.
///
/// # Errors
/// Returns the SQLite error.
pub fn remember_source(conn: &Connection, keys: &[&str], path: &Path) -> Result<()> {
    let Some(source) = LocalSource::read(path) else { return Ok(()) };
    let Some(path) = path.to_str() else { return Ok(()) };
    for key in keys.iter().filter(|key| !key.trim().is_empty() && **key != "0") {
        conn.execute(
            "INSERT OR REPLACE INTO drive_sources(key, path, bytes, modified) VALUES (?1, ?2, ?3, ?4)",
            params![key, path, i64::try_from(source.bytes)?, source.modified],
        )?;
        conn.execute(
            "UPDATE drive_items SET next_try = 0 WHERE state = 0 AND error != '' AND msg_id IN (
                 SELECT i.msg_id FROM drive_items i JOIN messages m ON m.msg_id = i.msg_id
                 WHERE i.state = 0 AND i.error != '' AND json_valid(m.raw_json)
                   AND json_extract(m.raw_json, '$.link_url') = ?1)",
            [key],
        )?;
    }
    Ok(())
}

/// Where the user saved the file at `url`, else sent the message `msg_id` from, while there is still
/// a file. The user may have changed it since.
///
/// # Errors
/// Returns the SQLite error.
pub fn saved_path(conn: &Connection, url: &str, msg_id: Option<&str>) -> Result<Option<std::path::PathBuf>> {
    let mut found = conn.prepare(
        "SELECT path FROM drive_sources
         WHERE key IN (?1, ?2, (SELECT cli_msg_id FROM messages WHERE msg_id = ?2)) AND key NOT IN ('', '0')
         ORDER BY key = ?1 DESC",
    )?;
    let paths = found.query_map(params![url, msg_id], |r| r.get::<_, String>(0))?;
    let paths = paths.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(paths.into_iter().map(std::path::PathBuf::from).find(|path| path.is_file()))
}

/// The user's copy of the file of a message, when it is still what was sent or saved.
fn local_source(conn: &Connection, msg_id: &str) -> Result<Option<LocalSource>> {
    let mut found = conn.prepare(
        "SELECT s.path, s.bytes, s.modified FROM messages m
         JOIN drive_items i ON i.msg_id = m.msg_id AND i.kind IN ('document', 'video')
         JOIN drive_sources s ON s.key IN (m.msg_id, m.cli_msg_id,
             CASE WHEN json_valid(m.raw_json) THEN json_extract(m.raw_json, '$.link_url') END)
         WHERE m.msg_id = ?1",
    )?;
    let rows = found.query_map([msg_id], |r| {
        let bytes = u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0);
        Ok(LocalSource { path: r.get::<_, String>(0)?.into(), bytes, modified: r.get(2)? })
    })?;
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().find(|source| LocalSource::read(&source.path).as_ref() == Some(source)))
}

/// Origin of the file of a message. A voice message gives the copy the app plays first.
///
/// # Errors
/// Returns the SQLite error.
pub fn origin(conn: &Connection, msg_id: &str) -> Result<Origin> {
    let raw: Option<String> = conn
        .query_row("SELECT COALESCE(raw_json, '') FROM messages WHERE msg_id = ?1", [msg_id], |r| r.get(0))
        .optional()?;
    let restored = conn.query_row("SELECT EXISTS(SELECT 1 FROM backup_media WHERE msg_id = ?1)", [msg_id], |r| r.get(0))?;
    let raw: serde_json::Value = raw.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default();
    let mut urls: Vec<String> = Vec::new();
    let is_voice: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM drive_items WHERE msg_id = ?1 AND kind = 'voice')",
        [msg_id],
        |r| r.get(0),
    )?;
    let playable = is_voice
        .then(|| crate::chat::voice_playback_url_from(raw["link_url"].as_str(), raw.get("history_source")))
        .flatten();
    let links = [playable.as_deref(), raw["photo_original_url"].as_str(), raw["link_url"].as_str()];
    for url in links.into_iter().flatten().map(str::trim) {
        if crate::endpoints::is_zalo_media_url(url) && !urls.iter().any(|known| known == url) {
            urls.push(url.to_owned());
        }
    }
    let link = playable.as_deref().or(raw["link_url"].as_str()).map(str::trim);
    let link = link.filter(|url| url.starts_with("https://") || url.starts_with("http://")).map(str::to_owned);
    Ok(Origin { urls, link, restored, local: local_source(conn, msg_id)? })
}

/// State of one file, for the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileState {
    Waiting { bytes: Option<u64>, error: String },
    Stored { bytes: u64 },
    Skipped { error: String },
}

/// Files of one conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreadFiles {
    pub choice: Option<Choice>,
    pub files: std::collections::HashMap<String, FileState>,
    /// Copies on this machine by message; [`thread_files`] leaves them out.
    pub local: std::collections::HashMap<String, crate::drive_local::LocalCopy>,
    /// What [`queued`] found; [`thread_files`] leaves it out.
    pub queued: HashMap<String, bool>,
}

/// Where the files of one row of the chat stand: a message, or an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    Stored,
    /// What is missing on Drive can no longer be had.
    Expired,
    /// Large files wait for the user's answer.
    Large,
    Failed(String),
    /// Goes up without a further question; `soon` when it does not wait for the schedule.
    Queued { soon: bool },
    /// Not on Drive, and nothing will put it there by itself.
    Missing,
}

/// The files of one row of the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub state: RowState,
    /// Messages whose file can still be stored.
    pub ids: Vec<String>,
    pub stored: usize,
    pub total: usize,
    /// Size of what `state` is about, once it is known.
    pub bytes: Option<u64>,
}

impl ThreadFiles {
    /// Sum up the files of the messages `ids`; `None` when none of them has one. Without `store`,
    /// while it is off, a file is on Drive or it is not.
    #[must_use]
    pub fn row(&self, store: Option<&FileStore>, ids: &[&str]) -> Option<Row> {
        let all: Vec<(&str, &FileState)> = ids.iter().filter_map(|id| Some((*id, self.files.get(*id)?))).collect();
        let stored: Vec<u64> =
            all.iter().filter_map(|(_, s)| if let FileState::Stored { bytes } = s { Some(*bytes) } else { None }).collect();
        let error = |state: &FileState| match state {
            FileState::Waiting { error, .. } | FileState::Skipped { error } => error.clone(),
            FileState::Stored { .. } => String::new(),
        };
        let expired = |state: &FileState| error(state) == crate::drive_sync::EXPIRED;
        let open: Vec<(&str, &FileState)> =
            all.iter().filter(|(_, s)| !matches!(s, FileState::Stored { .. }) && !expired(s)).copied().collect();
        let size = |state: &FileState| if let FileState::Waiting { bytes, .. } = state { *bytes } else { None };
        let asked = |id: &str| self.queued.get(id).copied();
        let row = |state, bytes| {
            let ids = open.iter().map(|(id, _)| (*id).to_owned()).collect();
            Some(Row { state, ids, stored: stored.len(), total: all.len(), bytes })
        };
        if all.is_empty() {
            return None;
        }
        if stored.len() == all.len() {
            return row(RowState::Stored, Some(stored.iter().sum()));
        }
        if open.is_empty() {
            return row(RowState::Expired, None);
        }
        let bytes = open.iter().map(|(_, s)| size(s)).sum();
        let Some(store) = store else { return row(RowState::Missing, bytes) };
        let large = |state: &FileState| size(state).is_some_and(|bytes| store.is_large(bytes));
        if store.large == Large::Ask && open.iter().all(|(id, s)| large(s) && asked(id).is_none()) {
            return row(RowState::Large, bytes);
        }
        if let Some(error) = open.iter().map(|(_, s)| error(s)).find(|error| !error.is_empty()) {
            return row(RowState::Failed(error), bytes);
        }
        if open.iter().all(|(id, _)| asked(id).is_some()) {
            let soon = store.when == When::Now || open.iter().all(|(id, _)| asked(id) == Some(true));
            return row(RowState::Queued { soon }, bytes);
        }
        row(RowState::Missing, bytes)
    }
}

/// Every file of a conversation and the choice made for it.
///
/// # Errors
/// Returns the SQLite error.
pub fn thread_files(conn: &Connection, thread_id: &str) -> Result<ThreadFiles> {
    let choice = choices(conn)?.get(thread_id).copied();
    let mut found = conn.prepare("SELECT msg_id, state, bytes, error FROM drive_items WHERE thread_id = ?1 AND state != 3")?;
    let rows = found.query_map([thread_id], |r| {
        let bytes = r.get::<_, Option<i64>>(2)?.and_then(|n| u64::try_from(n).ok());
        let state = match r.get::<_, i64>(1)? {
            1 => FileState::Stored { bytes: bytes.unwrap_or(0) },
            2 => FileState::Skipped { error: r.get(3)? },
            _ => FileState::Waiting { bytes, error: r.get(3)? },
        };
        Ok((r.get(0)?, state))
    })?;
    Ok(ThreadFiles { choice, files: rows.collect::<rusqlite::Result<_>>()?, ..Default::default() })
}

/// Totals for the settings page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    pub stored: u64,
    /// Space used on Drive.
    pub bytes: u64,
    /// Files that will go up by themselves or were asked for.
    pub waiting: u64,
}

/// Count what is stored and what waits. `scope_of` is that of [`next_item`].
///
/// # Errors
/// Returns the SQLite error.
pub fn totals(conn: &Connection, store: &FileStore, scope_of: &dyn Fn(&str, bool) -> Scope) -> Result<Totals> {
    let positive = |n: i64| u64::try_from(n).unwrap_or(0);
    let largest = i64::try_from(store.limit()).unwrap_or(i64::MAX);
    let (stored, bytes, mut waiting) = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM drive_items WHERE state = 1),
                (SELECT COALESCE(SUM(stored_bytes), 0) FROM drive_files),
                (SELECT COUNT(*) FROM drive_items
                 WHERE state = 0 AND (forced = 1 OR (forced = 2 AND COALESCE(bytes, 0) <= ?1)))",
        [largest],
        |r| Ok((positive(r.get(0)?), positive(r.get(1)?), positive(r.get(2)?))),
    )?;
    let mut count = conn.prepare(
        "SELECT COUNT(*) FROM drive_items
         WHERE state = 0 AND forced = 0 AND thread_id = ?1 AND ts >= ?2 AND COALESCE(bytes, 0) <= ?3
           AND ((kind = 'photo' AND ?4) OR (kind = 'video' AND ?5) OR (kind = 'document' AND ?6) OR (kind = 'voice' AND ?7))",
    )?;
    for (thread, is_group) in waiting_threads(conn)? {
        let since = match scope_of(&thread, is_group) {
            Scope::All => 0,
            Scope::New => store.since_ms,
            Scope::Ask | Scope::Never => continue,
        };
        let wanted = params![thread, since, largest, store.photos, store.videos, store.documents, store.voices];
        waiting += positive(count.query_row(wanted, |r| r.get(0))?);
    }
    Ok(Totals { stored, bytes, waiting })
}

/// Conversations with waiting files, and whether each is a group. One the app does not list yet is
/// left out: nothing tells how to treat it.
fn waiting_threads(conn: &Connection) -> Result<Vec<(String, bool)>> {
    let mut threads = conn.prepare(
        "SELECT DISTINCT i.thread_id, COALESCE(t.is_group, 1) FROM drive_items i
         JOIN threads t ON t.thread_id = i.thread_id WHERE i.state = 0",
    )?;
    let rows = threads.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Where the file of a message is on Drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub drive_id: String,
    /// SHA-256 of the original content.
    pub hash: String,
    pub bytes: u64,
}

/// The stored file of a message, `None` when it is not on Drive.
///
/// # Errors
/// Returns the SQLite error.
pub fn find(conn: &Connection, msg_id: &str) -> Result<Option<Stored>> {
    let found = conn.query_row(
        "SELECT f.drive_id, f.hash, f.bytes FROM drive_items i JOIN drive_files f ON f.hash = i.hash
         WHERE i.msg_id = ?1 AND i.state = 1",
        [msg_id],
        |r| Ok(Stored { drive_id: r.get(0)?, hash: r.get(1)?, bytes: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0) }),
    );
    Ok(found.optional()?)
}

/// Add what the database of this machine, `current`, knows to a restored one: files uploaded and
/// choices made since the backup.
///
/// # Errors
/// Returns the SQLite error.
pub(crate) fn merge_from(restored: &Connection, current: &Path) -> Result<()> {
    let current = current.to_str().context("Đường dẫn thư mục dữ liệu không hợp lệ")?;
    restored.execute("ATTACH DATABASE ?1 AS live", [current])?;
    let merged = (|| -> Result<()> {
        let known: bool = restored.query_row(
            "SELECT EXISTS(SELECT 1 FROM live.sqlite_master WHERE type = 'table' AND name = 'drive_items')",
            [],
            |r| r.get(0),
        )?;
        if known {
            restored.execute_batch(
                "INSERT OR IGNORE INTO main.drive_files SELECT * FROM live.drive_files;
                 INSERT OR REPLACE INTO main.drive_threads SELECT * FROM live.drive_threads;
                 UPDATE main.drive_items AS i SET state = 1, hash = l.hash, bytes = l.bytes, error = ''
                     FROM live.drive_items AS l WHERE l.msg_id = i.msg_id AND l.state = 1 AND i.state != 1;
                 UPDATE main.drive_items AS i SET state = 2, hash = NULL, error = '' FROM live.drive_items AS l
                     WHERE l.msg_id = i.msg_id AND l.state = 2 AND i.state = 1
                       AND NOT EXISTS(SELECT 1 FROM live.drive_files f WHERE f.hash = i.hash);
                 DELETE FROM main.drive_files WHERE hash NOT IN (SELECT hash FROM live.drive_files)
                     AND NOT EXISTS(SELECT 1 FROM main.drive_items i WHERE i.hash = main.drive_files.hash);",
            )?;
            let pins: bool = restored.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('drive_items', 'live') WHERE name = 'pinned')
                    AND EXISTS(SELECT 1 FROM pragma_table_info('drive_items', 'main') WHERE name = 'pinned')",
                [],
                |r| r.get(0),
            )?;
            if pins {
                restored.execute_batch(
                    "UPDATE main.drive_items AS i SET pinned = l.pinned FROM live.drive_items AS l WHERE l.msg_id = i.msg_id;",
                )?;
            }
        }
        crate::google_copy::merge_live(restored)
    })();
    let detached = restored.execute("DETACH DATABASE live", []);
    merged?;
    detached?;
    Ok(())
}

/// A sealed copy of a file, ready to go up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub hash: String,
    pub bytes: u64,
    pub stored_bytes: u64,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 and size of the content of `path`.
///
/// # Errors
/// Returns an error when the file cannot be read.
pub fn fingerprint(path: &Path) -> Result<(String, u64)> {
    let mut hash = Sha256::new();
    let bytes = io::copy(&mut File::open(path).context("Không đọc được tệp")?, &mut hash)?;
    Ok((hex(&hash.finalize()), bytes))
}

struct Counter(u64);

impl Write for Counter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 += data.len() as u64;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Whether lossless compression saves at least a twentieth of the file.
fn shrinks(path: &Path, bytes: u64) -> Result<bool> {
    let mut encoder = zstd::stream::Encoder::new(Counter(0), 3)?;
    io::copy(&mut File::open(path)?, &mut encoder)?;
    Ok(encoder.finish()?.0 < bytes - bytes / 20)
}

/// Seal `source` into the new file `target`, compressed first when `kind` may gain from it and it
/// really does. The original is only read.
///
/// # Errors
/// Returns an error when the store has no key, a file cannot be read or written, the source
/// changed meanwhile, or the run was cancelled. No target is left then.
pub fn seal(store: &FileStore, kind: Kind, source: &Path, target: &Path, cancelled: &AtomicBool) -> Result<Sealed> {
    let key = store.keys.first().context("Chưa bật kho tệp")?;
    let (hash, bytes) = fingerprint(source)?;
    let compress = kind == Kind::Document && shrinks(source, bytes)?;
    let written = (|| -> Result<u64> {
        let out = BufWriter::new(new_archive_file(target)?);
        let mut sealed = SealWriter::create(out, &key.0, KEY_ITERATIONS, cancelled)?;
        let mut again = Sha256::new();
        let mut input = Tee { input: File::open(source)?, hash: &mut again };
        sealed.write_all(&[if compress { ZSTD } else { PLAIN }])?;
        let sealed = if compress {
            let mut encoder = zstd::stream::Encoder::new(sealed, 3)?;
            io::copy(&mut input, &mut encoder)?;
            encoder.finish()?
        } else {
            io::copy(&mut input, &mut sealed)?;
            sealed
        };
        let file = sealed.finish()?.into_inner().map_err(|e| e.into_error())?;
        file.sync_all()?;
        if hex(&again.finalize()) != hash {
            bail!("Tệp đang được thay đổi, sẽ thử lại sau");
        }
        Ok(file.metadata()?.len())
    })();
    match written {
        Ok(stored_bytes) => Ok(Sealed { hash, bytes, stored_bytes }),
        Err(e) => {
            let _ = fs::remove_file(target);
            Err(e)
        }
    }
}

struct Tee<'a, R> {
    input: R,
    hash: &'a mut Sha256,
}

impl<R: Read> Read for Tee<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let read = self.input.read(out)?;
        self.hash.update(&out[..read]);
        Ok(read)
    }
}

/// Write the original content of the stored file `source` to the new file `target`, checked
/// against `hash`.
///
/// # Errors
/// Returns an error when no key of this account opens the file, it is damaged, or it cannot be
/// written. No target is left then.
pub fn open(store: &FileStore, source: &Path, target: &Path, hash: &str, cancelled: &AtomicBool) -> Result<()> {
    for key in &store.keys {
        let written = (|| -> Result<()> {
            let mut plain = OpenReader::open(BufReader::new(File::open(source)?), &key.0, cancelled)?;
            let mut form = [0u8; 1];
            plain.read_exact(&mut form)?;
            let content: Box<dyn Read + '_> = match form[0] {
                PLAIN => Box::new(plain),
                ZSTD => Box::new(zstd::stream::Decoder::new(plain)?),
                _ => bail!("Tệp được lưu bởi phiên bản mới hơn; hãy cập nhật ứng dụng"),
            };
            let mut seen = Sha256::new();
            let mut out = new_archive_file(target)?;
            io::copy(&mut Tee { input: content, hash: &mut seen }, &mut out)?;
            out.sync_all()?;
            if hex(&seen.finalize()) != hash {
                bail!("Tệp trên Google Drive không khớp với bản gốc");
            }
            Ok(())
        })();
        let Err(error) = written else { return Ok(()) };
        let _ = fs::remove_file(target);
        if !format!("{error:#}").contains(WRONG_PASSWORD) {
            return Err(error);
        }
    }
    bail!("Máy này chưa có khóa của kho tệp. Hãy khôi phục bản sao lưu mới nhất")
}

/// Put the file of `item`, found at `source`, on Drive and record it. Content already there is
/// only linked. `work` is a private folder.
///
/// # Errors
/// Returns a Vietnamese error when reading, sealing, uploading or recording fails; the item then
/// stays as it was.
pub(crate) async fn upload(
    drive: &Drive,
    (db, uin): (&Path, &str),
    store: &FileStore,
    item: &Item,
    (source, work): (&Path, &Path),
    cancelled: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<Stored> {
    let (hash, bytes) = fingerprint(source)?;
    let known: Option<String> = connect(db)?
        .query_row("SELECT drive_id FROM drive_files WHERE hash = ?1", [&hash], |r| r.get(0))
        .optional()?;
    let (drive_id, sealed) = match known {
        Some(id) => (id, None),
        None => {
            let mut raw = [0u8; 16];
            getrandom::fill(&mut raw).map_err(|_| anyhow::anyhow!("Không tạo được số ngẫu nhiên"))?;
            let path = work.join(format!("{}.{FILE_EXTENSION}", hex(&raw)));
            let sealed = seal(store, item.kind, source, &path, cancelled)?;
            let month = chrono::DateTime::from_timestamp_millis(item.ts).unwrap_or_default().format("%Y-%m").to_string();
            let sent = drive.upload_stored(&path, uin, &month, progress).await;
            let _ = fs::remove_file(&path);
            (sent?, Some(sealed))
        }
    };
    let bytes_db = i64::try_from(bytes).unwrap_or(i64::MAX);
    let mut conn = connect(db)?;
    let tx = conn.transaction()?;
    if let Some(sealed) = sealed {
        tx.execute(
            "INSERT OR REPLACE INTO drive_files(hash, drive_id, bytes, stored_bytes, uploaded_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sealed.hash, drive_id, bytes_db, i64::try_from(sealed.stored_bytes).unwrap_or(i64::MAX), crate::login::unix_now()],
        )?;
    }
    tx.execute(
        "UPDATE drive_items SET state = CASE state WHEN 3 THEN 3 ELSE 1 END, hash = ?2, bytes = ?3, error = '' WHERE msg_id = ?1",
        params![item.msg_id, hash, bytes_db],
    )?;
    tx.commit()?;
    Ok(Stored { drive_id, hash, bytes })
}

/// A connection for the background work, patient with the app's own writes.
pub(crate) fn connect(db: &Path) -> Result<Connection> {
    let conn = Connection::open(db)?;
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    Ok(conn)
}
