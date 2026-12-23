//! Folders for the messages of the account's own Cloud conversation ("Kho").
//!
//! A folder only groups messages on this machine: nothing is sent to Zalo and no message is
//! changed. Links are keyed by message id, never by conversation id, because the Cloud
//! conversation id can differ between sessions. A message sent from here starts with a local id
//! that the server echo replaces; a trigger moves the link along, and the client id kept in the
//! link matches a message that was not stored yet when it was filed.

use std::collections::HashMap;

use anyhow::{bail, Result};
use rusqlite::{params, Connection};

/// Longest folder name, in characters.
pub const MAX_NAME_CHARS: usize = 60;

/// Shown when a folder name is already used (ignoring letter case).
pub const DUPLICATE_NAME: &str = "Tên thư mục đã tồn tại";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: i64,
    pub name: String,
}

/// The ids one message is known by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ItemRef {
    pub msg_id: String,
    /// Client id, empty when unknown.
    pub cli_msg_id: String,
}

impl ItemRef {
    /// `cli_msg_id` falls back to the digits of a local `out_<client id>` id.
    pub fn new(msg_id: &str, cli_msg_id: &str) -> Self {
        let cli = match cli_msg_id.trim() {
            "" | "0" => msg_id
                .strip_prefix("out_")
                .filter(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
                .unwrap_or_default(),
            cli => cli,
        };
        Self { msg_id: msg_id.to_owned(), cli_msg_id: cli.to_owned() }
    }
}

/// Folder of every filed message, looked up by either id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderLinks {
    by_msg: HashMap<String, i64>,
    by_cli: HashMap<String, i64>,
}

impl FolderLinks {
    pub fn folder_of(&self, item: &ItemRef) -> Option<i64> {
        self.by_msg.get(&item.msg_id).copied().or_else(|| {
            (!item.cli_msg_id.is_empty()).then(|| self.by_cli.get(&item.cli_msg_id).copied()).flatten()
        })
    }
}

/// The folder list and links read together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderState {
    pub folders: Vec<Folder>,
    pub links: FolderLinks,
}

/// Create the folder tables and the id trigger (idempotent, no transaction of its own). The
/// account database gets them from the `user_version` ladder ([`crate::store_migration`]).
///
/// # Errors
/// Returns the SQLite error.
pub fn ensure_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS cloud_folders (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id TEXT NOT NULL,
            name TEXT NOT NULL CHECK(length(trim(name)) > 0),
            name_key TEXT NOT NULL,
            position INTEGER NOT NULL,
            UNIQUE(account_id, name_key), UNIQUE(account_id, id)
        );
        CREATE TABLE IF NOT EXISTS cloud_folder_items (
            account_id TEXT NOT NULL,
            msg_id TEXT NOT NULL CHECK(length(msg_id) > 0),
            cli_msg_id TEXT NOT NULL DEFAULT '',
            folder_id INTEGER NOT NULL,
            PRIMARY KEY(account_id, msg_id),
            FOREIGN KEY(account_id, folder_id) REFERENCES cloud_folders(account_id, id)
                ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS cloud_folder_items_msg ON cloud_folder_items(msg_id);
        CREATE INDEX IF NOT EXISTS cloud_folder_items_folder
            ON cloud_folder_items(account_id, folder_id);
        CREATE TRIGGER IF NOT EXISTS cloud_folder_items_follow_id
        AFTER UPDATE OF msg_id ON messages WHEN OLD.msg_id != NEW.msg_id
        BEGIN
            UPDATE OR REPLACE cloud_folder_items SET msg_id = NEW.msg_id WHERE msg_id = OLD.msg_id;
        END;",
    )?;
    Ok(())
}

/// Folder operations of one account.
pub struct CloudFolders<'a> {
    conn: &'a Connection,
    account: &'a str,
}

impl<'a> CloudFolders<'a> {
    /// # Errors
    /// Rejects an account id that is not safe to use.
    pub fn new(conn: &'a Connection, account: &'a str) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(account) {
            bail!("Thiếu mã tài khoản hiện tại");
        }
        Ok(Self { conn, account })
    }

    /// Folders in the order they were created, with the folder of every filed message.
    ///
    /// # Errors
    /// Returns the SQLite error.
    pub fn state(&self) -> Result<FolderState> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name FROM cloud_folders WHERE account_id = ?1 ORDER BY position, id")?;
        let folders = stmt
            .query_map([self.account], |r| Ok(Folder { id: r.get(0)?, name: r.get(1)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut links = FolderLinks::default();
        let mut stmt = self
            .conn
            .prepare("SELECT msg_id, cli_msg_id, folder_id FROM cloud_folder_items WHERE account_id = ?1")?;
        let rows = stmt.query_map([self.account], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })?;
        for row in rows {
            let (msg, cli, folder) = row?;
            if !cli.is_empty() {
                links.by_cli.insert(cli, folder);
            }
            links.by_msg.insert(msg, folder);
        }
        Ok(FolderState { folders, links })
    }

    fn checked_name(&self, name: &str, except: Option<i64>) -> Result<String> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            bail!("Tên thư mục không được để trống");
        }
        if name.chars().count() > MAX_NAME_CHARS {
            bail!("Tên thư mục dài tối đa {MAX_NAME_CHARS} ký tự");
        }
        let taken: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM cloud_folders
             WHERE account_id = ?1 AND name_key = ?2 AND (?3 IS NULL OR id != ?3))",
            params![self.account, name.to_lowercase(), except],
            |r| r.get(0),
        )?;
        if taken {
            bail!(DUPLICATE_NAME);
        }
        Ok(name)
    }

    /// # Errors
    /// Rejects an empty, too long or already used name; otherwise returns the SQLite error.
    pub fn create(&self, name: &str) -> Result<Folder> {
        let name = self.checked_name(name, None)?;
        self.conn.execute(
            "INSERT INTO cloud_folders(account_id, name, name_key, position)
             SELECT ?1, ?2, ?3, COALESCE(MAX(position), -1) + 1 FROM cloud_folders WHERE account_id = ?1",
            params![self.account, name, name.to_lowercase()],
        )?;
        Ok(Folder { id: self.conn.last_insert_rowid(), name })
    }

    /// Create a folder and file `items` in it, or do neither.
    ///
    /// # Errors
    /// As [`Self::create`] and [`Self::move_items`].
    pub fn create_with(&self, name: &str, items: &[ItemRef]) -> Result<Folder> {
        let tx = self.conn.unchecked_transaction()?;
        let folder = self.create(name)?;
        self.put(items, Some(folder.id))?;
        tx.commit()?;
        Ok(folder)
    }

    /// # Errors
    /// As [`Self::create`]; also when the folder is gone.
    pub fn rename(&self, id: i64, name: &str) -> Result<()> {
        let name = self.checked_name(name, Some(id))?;
        let changed = self.conn.execute(
            "UPDATE cloud_folders SET name = ?3, name_key = ?4 WHERE account_id = ?1 AND id = ?2",
            params![self.account, id, name, name.to_lowercase()],
        )?;
        if changed == 0 {
            bail!("Thư mục không còn tồn tại");
        }
        Ok(())
    }

    /// Delete a folder; its messages stay and become unfiled.
    ///
    /// # Errors
    /// Returns the SQLite error.
    pub fn delete(&self, id: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for sql in [
            "DELETE FROM cloud_folder_items WHERE account_id = ?1 AND folder_id = ?2",
            "DELETE FROM cloud_folders WHERE account_id = ?1 AND id = ?2",
        ] {
            tx.execute(sql, params![self.account, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Put `items` into `folder` (`None` = unfiled), taking them out of the one they were in.
    ///
    /// # Errors
    /// When the folder is gone, or the SQLite error; nothing is moved then.
    pub fn move_items(&self, items: &[ItemRef], folder: Option<i64>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.put(items, folder)?;
        tx.commit()?;
        Ok(())
    }

    fn put(&self, items: &[ItemRef], folder: Option<i64>) -> Result<()> {
        if let Some(id) = folder {
            let exists: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM cloud_folders WHERE account_id = ?1 AND id = ?2)",
                params![self.account, id],
                |r| r.get(0),
            )?;
            if !exists {
                bail!("Thư mục không còn tồn tại");
            }
        }
        for item in items.iter().filter(|i| !i.msg_id.is_empty()) {
            self.conn.execute(
                "DELETE FROM cloud_folder_items
                 WHERE account_id = ?1 AND (msg_id = ?2 OR (?3 != '' AND cli_msg_id = ?3))",
                params![self.account, item.msg_id, item.cli_msg_id],
            )?;
            if let Some(id) = folder {
                self.conn.execute(
                    "INSERT INTO cloud_folder_items(account_id, msg_id, cli_msg_id, folder_id)
                     VALUES(?1, ?2, ?3, ?4)",
                    params![self.account, item.msg_id, item.cli_msg_id, id],
                )?;
            }
        }
        Ok(())
    }
}
