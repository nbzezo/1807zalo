//! Account-scoped labels shared by conversations, personal notes, tasks and folder filters.

use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::collections::HashMap;

use crate::app_core::settings::AppSettings;

pub const DEFAULT_LABELS: [(&str, [u8; 3]); 6] = [
    ("Khách hàng", [0xEF, 0x44, 0x44]),
    ("Gia đình", [0x22, 0xC5, 0x5E]),
    ("Công việc", [0xF9, 0x73, 0x16]),
    ("Bạn bè", [0xA8, 0x55, 0xF7]),
    ("Trả lời sau", [0xEA, 0xB3, 0x08]),
    ("Đồng nghiệp", [0x3B, 0x82, 0xF6]),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub id: i64,
    pub name: String,
    pub color: [u8; 3],
    pub position: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelTarget {
    Thread,
    Note,
    Task,
    Folder,
}

impl LabelTarget {
    fn key(self) -> &'static str {
        match self {
            Self::Thread => "thread",
            Self::Note => "note",
            Self::Task => "task",
            Self::Folder => "folder",
        }
    }
}

/// Create the label tables (idempotent, no transaction of its own). The account database gets
/// them from the `user_version` ladder ([`crate::store_migration`]); a schema change here needs
/// a ladder step too.
pub fn ensure_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS shared_labels (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id TEXT NOT NULL,
            name TEXT NOT NULL CHECK(length(trim(name)) > 0),
            name_key TEXT NOT NULL,
            color INTEGER NOT NULL CHECK(color BETWEEN 0 AND 16777215),
            position INTEGER NOT NULL,
            UNIQUE(account_id, name_key), UNIQUE(account_id, id)
        );
        CREATE TABLE IF NOT EXISTS shared_label_links (
            account_id TEXT NOT NULL,
            target_kind TEXT NOT NULL CHECK(target_kind IN ('thread','note','task','folder')),
            target_id TEXT NOT NULL CHECK(length(target_id) > 0),
            label_id INTEGER NOT NULL,
            PRIMARY KEY(account_id, target_kind, target_id, label_id),
            FOREIGN KEY(account_id, label_id) REFERENCES shared_labels(account_id, id)
                ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS shared_label_link_label
            ON shared_label_links(account_id, label_id);
        CREATE TABLE IF NOT EXISTS shared_label_migrations (
            account_id TEXT PRIMARY KEY,
            version INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

/// The caller supplies legacy preferences only after selecting the matching account.
pub struct Labels<'a> {
    conn: &'a Connection,
    account: &'a str,
}

impl<'a> Labels<'a> {
    pub fn new(conn: &'a Connection, account: &'a str) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(account) {
            bail!("Thiếu mã tài khoản hiện tại");
        }
        Ok(Self { conn, account })
    }

    /// Defaults, custom labels, associations and completion marker commit together.
    pub fn migrate_legacy(
        &self,
        threads: &HashMap<String, String>,
        folders: &[(String, Vec<String>)],
    ) -> Result<()> {
        let done = || {
            self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM shared_label_migrations WHERE account_id=?1)",
                [self.account],
                |row| row.get::<_, bool>(0),
            )
        };
        if done()? {
            return Ok(());
        }
        // Take the write lock first: SQLite refuses at once, without waiting, to let a
        // transaction write after it read what another connection has changed since.
        let tx = Transaction::new_unchecked(self.conn, TransactionBehavior::Immediate)?;
        let scoped = Labels::new(&tx, self.account)?;
        if !done()? {
            for (name, color) in DEFAULT_LABELS {
                scoped.create(name, color)?;
            }
            let mut entries: Vec<_> = threads.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (id, name) in entries {
                if name.trim().is_empty() {
                    continue;
                }
                let label = scoped.find_or_create_legacy(name)?;
                scoped.set_link(LabelTarget::Thread, id, label, true)?;
            }
            for (id, names) in folders {
                for name in names {
                    if name.trim().is_empty() {
                        continue;
                    }
                    let label = scoped.find_or_create_legacy(name)?;
                    scoped.set_link(LabelTarget::Folder, id, label, true)?;
                }
            }
            tx.execute(
                "INSERT INTO shared_label_migrations(account_id, version) VALUES(?1,1)",
                [self.account],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn find_or_create_legacy(&self, name: &str) -> Result<i64> {
        let found = self
            .conn
            .query_row(
                "SELECT id FROM shared_labels WHERE account_id=?1 AND name_key=?2",
                params![self.account, name.trim().to_lowercase()],
                |r| r.get(0),
            )
            .optional()?;
        match found {
            Some(id) => Ok(id),
            None => self.create(name, DEFAULT_LABELS[5].1),
        }
    }

    fn validate_name(&self, name: &str, except: Option<i64>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            bail!("Tên phân loại không được để trống");
        }
        let duplicate: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_labels WHERE account_id=?1
             AND name_key=?2 AND (?3 IS NULL OR id!=?3))",
            params![self.account, name.to_lowercase(), except],
            |r| r.get(0),
        )?;
        if duplicate {
            bail!("Tên phân loại đã tồn tại");
        }
        Ok(name.to_string())
    }

    pub fn create(&self, name: &str, color: [u8; 3]) -> Result<i64> {
        let name = self.validate_name(name, None)?;
        self.conn.execute(
            "INSERT INTO shared_labels(account_id,name,name_key,color,position)
             SELECT ?1,?2,?3,?4,COALESCE(MAX(position),-1)+1 FROM shared_labels
             WHERE account_id=?1",
            params![self.account, name, name.to_lowercase(), pack(color)],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list(&self) -> Result<Vec<Label>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,name,color,position FROM shared_labels WHERE account_id=?1
             ORDER BY position,id",
        )?;
        let rows = stmt.query_map([self.account], |r| {
            let color: u32 = r.get(2)?;
            Ok(Label {
                id: r.get(0)?,
                name: r.get(1)?,
                color: [(color >> 16) as u8, (color >> 8) as u8, color as u8],
                position: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn edit(&self, id: i64, name: &str, color: [u8; 3]) -> Result<()> {
        self.require_label(id)?;
        let name = self.validate_name(name, Some(id))?;
        self.conn.execute(
            "UPDATE shared_labels SET name=?3,name_key=?4,color=?5 WHERE account_id=?1 AND id=?2",
            params![self.account, id, name, name.to_lowercase(), pack(color)],
        )?;
        Ok(())
    }

    fn require_label(&self, id: i64) -> Result<()> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_labels WHERE account_id=?1 AND id=?2)",
            params![self.account, id],
            |r| r.get(0),
        )?;
        if !exists {
            bail!("Phân loại không còn tồn tại trong tài khoản này");
        }
        Ok(())
    }

    pub fn set_link(&self, target: LabelTarget, id: &str, label: i64, enabled: bool) -> Result<()> {
        self.require_label(label)?;
        if id.is_empty() {
            bail!("Thiếu mã đối tượng");
        }
        if enabled {
            self.conn.execute(
                "INSERT OR IGNORE INTO shared_label_links(account_id,target_kind,target_id,label_id)
                 VALUES(?1,?2,?3,?4)", params![self.account, target.key(), id, label],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM shared_label_links WHERE account_id=?1 AND target_kind=?2
                 AND target_id=?3 AND label_id=?4",
                params![self.account, target.key(), id, label],
            )?;
        }
        Ok(())
    }

    pub fn clear_links(&self, target: LabelTarget, id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM shared_label_links WHERE account_id=?1 AND target_kind=?2 AND target_id=?3",
            params![self.account, target.key(), id],
        )?;
        Ok(())
    }

    /// IDs are returned in label order, including for folder OR filters.
    pub fn links(&self, target: LabelTarget) -> Result<HashMap<String, Vec<i64>>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.target_id,l.label_id FROM shared_label_links l JOIN shared_labels s
             ON s.account_id=l.account_id AND s.id=l.label_id
             WHERE l.account_id=?1 AND l.target_kind=?2 ORDER BY s.position,s.id",
        )?;
        let mut links: HashMap<String, Vec<i64>> = HashMap::new();
        let rows = stmt.query_map(params![self.account, target.key()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (id, label) = row?;
            links.entry(id).or_default().push(label);
        }
        Ok(links)
    }

    pub fn reorder(&self, ids: &[i64]) -> Result<()> {
        let current = self.list()?;
        let mut unique = ids.to_vec();
        unique.sort_unstable();
        unique.dedup();
        if unique.len() != current.len()
            || ids.len() != current.len()
            || current.iter().any(|label| !unique.contains(&label.id))
        {
            bail!("Danh sách sắp xếp phân loại không hợp lệ");
        }
        let tx = self.conn.unchecked_transaction()?;
        for (position, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE shared_labels SET position=?3 WHERE account_id=?1 AND id=?2",
                params![self.account, id, position as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// How many conversations, notes, tasks and folders carry each label.
    pub fn usage(&self) -> Result<HashMap<i64, usize>> {
        let mut stmt = self.conn.prepare(
            "SELECT label_id, COUNT(*) FROM shared_label_links WHERE account_id=?1 GROUP BY label_id",
        )?;
        let rows = stmt.query_map(params![self.account], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut usage = HashMap::new();
        for row in rows {
            let (id, count) = row?;
            usage.insert(id, usize::try_from(count).unwrap_or(0));
        }
        Ok(usage)
    }

    /// Called only after the UI confirms removal across all target kinds.
    pub fn delete(&self, id: i64) -> Result<()> {
        self.require_label(id)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM shared_label_links WHERE account_id=?1 AND label_id=?2",
            params![self.account, id],
        )?;
        tx.execute(
            "DELETE FROM shared_labels WHERE account_id=?1 AND id=?2",
            params![self.account, id],
        )?;
        tx.commit()?;
        Ok(())
    }
}

/// The labels of an account and what they are attached to.
#[derive(Debug, Default)]
pub struct LabelSet {
    pub catalog: Vec<Label>,
    /// Label ids by conversation id.
    pub threads: HashMap<String, Vec<i64>>,
    /// Label ids by folder name.
    pub folders: HashMap<String, Vec<i64>>,
}

impl LabelSet {
    /// Read the labels of `account`, after taking over the ones older versions kept in `settings`.
    pub fn load(conn: &Connection, account: &str, settings: &AppSettings) -> Result<Self> {
        let labels = Labels::new(conn, account)?;
        let folders: Vec<_> = settings.chat_folders.iter().map(|f| (f.name.clone(), f.labels.clone())).collect();
        labels.migrate_legacy(&settings.thread_labels, &folders)?;
        Ok(Self {
            catalog: labels.list()?,
            threads: labels.links(LabelTarget::Thread)?,
            folders: labels.links(LabelTarget::Folder)?,
        })
    }
}

pub fn matches_any(attached: &[i64], selected: &[i64]) -> bool {
    selected.is_empty() || attached.iter().any(|id| selected.contains(id))
}

fn pack(color: [u8; 3]) -> u32 {
    (u32::from(color[0]) << 16) | (u32::from(color[1]) << 8) | u32::from(color[2])
}
