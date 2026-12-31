//! Documents of conversations that the user opens with Google Docs, Sheets or Slides. Google can
//! only show what it can read, so such a copy goes to the user's own Drive as it is. The backups and
//! the files of the store stay sealed and have nothing to do with it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use reqwest::Url;
use rusqlite::{params, Connection, OptionalExtension};

use crate::drive_backup::{Drive, Shown, CHUNK};
use crate::local_backup::CANCELLED;

/// Schema step 24: which messages have a copy, and where it is.
pub(crate) const SCHEMA: &str = r#"
    CREATE TABLE IF NOT EXISTS google_copies (
        msg_id TEXT PRIMARY KEY,
        file_id TEXT NOT NULL,
        link TEXT NOT NULL,
        account TEXT NOT NULL
    );
    CREATE TRIGGER IF NOT EXISTS google_copies_follow_id
    AFTER UPDATE OF msg_id ON messages WHEN OLD.msg_id != NEW.msg_id
    BEGIN
        UPDATE OR REPLACE google_copies SET msg_id = NEW.msg_id WHERE msg_id = OLD.msg_id;
    END;
"#;

const NO_LINK: &str = "Google không cho biết địa chỉ của tệp, hãy thử lại";
const MB: u64 = 1024 * 1024;

/// The Google app that opens a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    Docs,
    Sheets,
    Slides,
    /// Shows the document but does not edit it.
    Viewer,
}

impl Editor {
    /// The app for the document `file_name`, `None` when Google has none.
    #[must_use]
    pub fn of(file_name: &str) -> Option<Self> {
        kind_of(file_name).map(|(editor, _)| editor)
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Docs => "Google Docs",
            Self::Sheets => "Google Sheets",
            Self::Slides => "Google Slides",
            Self::Viewer => "Google Drive",
        }
    }

    /// Type of the document of Google that the file becomes; `None` when it stays what it is.
    fn becomes(self) -> Option<&'static str> {
        match self {
            Self::Docs => Some("application/vnd.google-apps.document"),
            Self::Sheets => Some("application/vnd.google-apps.spreadsheet"),
            Self::Slides => Some("application/vnd.google-apps.presentation"),
            Self::Viewer => None,
        }
    }

    /// Largest file that Google turns into such a document, in megabytes.
    fn most_mb(self) -> Option<u64> {
        match self {
            Self::Docs => Some(50),
            Self::Sheets | Self::Slides => Some(100),
            Self::Viewer => None,
        }
    }
}

/// The app for a document, and the type of its content.
fn kind_of(file_name: &str) -> Option<(Editor, &'static str)> {
    Some(match crate::chat::attachment_file_extension(file_name).as_str() {
        "docx" => (Editor::Docs, "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        "doc" => (Editor::Docs, "application/msword"),
        "odt" => (Editor::Docs, "application/vnd.oasis.opendocument.text"),
        "rtf" => (Editor::Docs, "application/rtf"),
        "xlsx" => (Editor::Sheets, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        "xls" => (Editor::Sheets, "application/vnd.ms-excel"),
        "ods" => (Editor::Sheets, "application/vnd.oasis.opendocument.spreadsheet"),
        "csv" => (Editor::Sheets, "text/csv"),
        "pptx" => (Editor::Slides, "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
        "ppt" => (Editor::Slides, "application/vnd.ms-powerpoint"),
        "odp" => (Editor::Slides, "application/vnd.oasis.opendocument.presentation"),
        "pdf" => (Editor::Viewer, "application/pdf"),
        _ => return None,
    })
}

/// A document on the user's Drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleCopy {
    pub file_id: String,
    pub link: String,
    /// Email of the Google account it is in.
    pub account: String,
}

impl GoogleCopy {
    /// Address for the browser; `None` when the link does not lead to Google. A browser can be
    /// signed in to several accounts, so it says which one has the document.
    #[must_use]
    pub fn address(&self) -> Option<String> {
        let mut url = Url::parse(&self.link).ok()?;
        let of_google = matches!(url.host_str(), Some("docs.google.com" | "drive.google.com"));
        let plain = url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none();
        if !of_google || !plain {
            return None;
        }
        if self.account.contains('@') {
            url.query_pairs_mut().append_pair("authuser", &self.account);
        }
        Some(url.into())
    }
}

/// Put the document `path`, called `name`, on `drive` of the Google account `account`, for the user
/// `uin` to open. Once `stopped` is set nothing of it stays there.
///
/// # Errors
/// Returns a Vietnamese error when Google has no app for it, it is too large, it cannot be read,
/// the user stopped it, or Drive is full, refuses or cannot be reached.
pub async fn send(
    drive: &Drive,
    (uin, account): (&str, &str),
    path: &Path,
    name: &str,
    stopped: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<GoogleCopy> {
    let (editor, content_type) = kind_of(name).context("Google không mở được loại tệp này")?;
    let bytes = std::fs::metadata(path).context("Không đọc được tệp cần tải lên")?.len();
    if let Some(most) = editor.most_mb() {
        ensure!(bytes <= most * MB, "{} chỉ nhận tệp tới {most} MB", editor.name());
    }
    // Google shows the name of its own documents without an extension.
    let title = editor.becomes().and_then(|_| name.rsplit_once('.')).map_or(name, |(title, _)| title);
    let shown = Shown { title, content_type, becomes: editor.becomes() };
    // Whether Google may have the whole file before it says so.
    let last = AtomicBool::new(false);
    let progress = |done: u64, total: u64| {
        last.store(total.saturating_sub(done) <= CHUNK as u64, Ordering::SeqCst);
        progress(done, total);
    };
    let upload = drive.upload_shown(path, uin, shown, &progress);
    tokio::pin!(upload);
    let stop = async {
        while !stopped.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let made = tokio::select! {
        biased;
        made = &mut upload => Some(made?),
        () = stop => None,
    };
    let (file_id, link) = match made {
        Some(made) => made,
        None if last.load(Ordering::SeqCst) => upload.await?,
        None => bail!(CANCELLED),
    };
    let copy = GoogleCopy { file_id, link, account: account.to_owned() };
    let refused = if stopped.load(Ordering::SeqCst) {
        CANCELLED
    } else if copy.address().is_none() {
        NO_LINK
    } else {
        return Ok(copy);
    };
    let _ = drive.trash(&copy.file_id).await;
    bail!(refused)
}

fn read(row: &rusqlite::Row, first: usize) -> rusqlite::Result<GoogleCopy> {
    Ok(GoogleCopy { file_id: row.get(first)?, link: row.get(first + 1)?, account: row.get(first + 2)? })
}

/// The copies of the account, by message.
///
/// # Errors
/// Returns the SQLite error.
pub fn all(conn: &Connection) -> Result<HashMap<String, GoogleCopy>> {
    let mut found = conn.prepare("SELECT msg_id, file_id, link, account FROM google_copies")?;
    let found = found.query_map([], |row| Ok((row.get(0)?, read(row, 1)?)))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// The copy of the document in the message `msg_id`.
///
/// # Errors
/// Returns the SQLite error.
pub fn find(conn: &Connection, msg_id: &str) -> Result<Option<GoogleCopy>> {
    let mut found = conn.prepare("SELECT file_id, link, account FROM google_copies WHERE msg_id = ?1")?;
    Ok(found.query_row([msg_id], |row| read(row, 0)).optional()?)
}

/// Note where the copy of the document in `msg_id` is.
///
/// # Errors
/// Returns the SQLite error.
pub fn remember(conn: &Connection, msg_id: &str, copy: &GoogleCopy) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO google_copies(msg_id, file_id, link, account) VALUES (?1, ?2, ?3, ?4)",
        params![msg_id, copy.file_id, copy.link, copy.account],
    )?;
    Ok(())
}

/// The copy `file_id` of `msg_id` is gone.
///
/// # Errors
/// Returns the SQLite error.
pub fn forget(conn: &Connection, msg_id: &str, file_id: &str) -> Result<()> {
    conn.execute("DELETE FROM google_copies WHERE msg_id = ?1 AND file_id = ?2", [msg_id, file_id])?;
    Ok(())
}

/// Add the copies known to the attached database `live` to a restored one.
///
/// # Errors
/// Returns the SQLite error.
pub(crate) fn merge_live(restored: &Connection) -> Result<()> {
    let known: bool = restored.query_row(
        "SELECT EXISTS(SELECT 1 FROM live.sqlite_master WHERE type = 'table' AND name = 'google_copies')
            AND EXISTS(SELECT 1 FROM main.sqlite_master WHERE type = 'table' AND name = 'google_copies')",
        [],
        |row| row.get(0),
    )?;
    if known {
        restored.execute_batch(
            "INSERT OR REPLACE INTO main.google_copies(msg_id, file_id, link, account)
                 SELECT msg_id, file_id, link, account FROM live.google_copies;",
        )?;
    }
    Ok(())
}
