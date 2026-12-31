//! Versioned schema ladder of the per-account SQLite database (`PRAGMA user_version`).
//!
//! Every table of the account database (messages and threads, labels, outbox, personal notes,
//! personal tasks, scheduled sends) is created or upgraded only when the ladder runs, i.e. when
//! `user_version` is below [`SCHEMA_VERSION`]. An open of a current database creates nothing; the
//! full-text index and the delete-mark triggers are the deliberate exceptions (see
//! `MessageStore::migrate`). The marker lives inside the database file itself, so a deleted and
//! recreated file, or several `:memory:` connections, each migrate on their own.
//!
//! A schema change of any of those modules is a new [`Step`] here, a new arm of
//! `MessageStore::apply_step`, and a bump of [`SCHEMA_VERSION`]. Changing a module's
//! `apply_schema` alone does not reach databases that are already current.
//!
//! Before the first step that rewrites rows, a file database that already holds history is copied
//! to [`backup_path_for`] with the SQLite backup API. The ladder runs once per account activation
//! on a worker thread ([`prepare_account_db`]); `MessageStore::open` runs the same ladder if it is
//! the first to meet an old file.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::Connection;

/// Newest `user_version` this build writes. A database above it is refused.
pub const SCHEMA_VERSION: i64 = 24;

/// Whether the database of `conn` has been through the whole ladder.
///
/// # Errors
/// Returns the SQLite error.
pub fn is_current(conn: &Connection) -> Result<bool> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok(version >= SCHEMA_VERSION)
}

/// One rung of the ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// `user_version` a database has once this step ran.
    pub version: i64,
    /// Whether the step updates or deletes existing rows (the file is backed up first).
    pub rewrites_data: bool,
    pub name: &'static str,
}

/// The ladder, oldest first. Versions 3 and 4 were heals that step 2 now repeats. Step 10 is a
/// marker: from there every table of labels, outbox, notes, tasks and scheduled sends exists
/// (they come from `MessageStore::create_current_schema`, which every ladder run applies).
/// Step 11 adds the task list, section and event tables the same way; step 12 adds the note
/// block and parent columns; step 13 the saved task views table; step 14 the sender name
/// table, its triggers and the `(sender_name, ts)` index behind `from:` search; step 15 the
/// Cloud folder tables and the trigger that follows a message id change; step 16 the tagged
/// members of scheduled sends; step 17 the trigger that keeps edit history, saved items and
/// reminders with a message whose id changes; step 18 the catalogue of files on Google Drive,
/// filled with the messages already stored; step 19 its mark for files that stay on this machine;
/// step 20 lists the files of the messages stored as `chat.text`;
/// step 21 adds the table of the user's own copies of chat files;
/// step 22 lets files wait again that were refused because of a host known since;
/// step 23 adds the tables of the imported address book and its lookup queue.
pub const STEPS: &[Step] = &[
    Step { version: 1, rewrites_data: true, name: "drop_send_bubble_rows" },
    Step { version: 2, rewrites_data: true, name: "heal_sync_v2_rows" },
    Step { version: 5, rewrites_data: false, name: "backup_tables" },
    Step { version: 6, rewrites_data: false, name: "backup_preview_column" },
    Step { version: 7, rewrites_data: true, name: "clear_recalled_backup_media" },
    Step { version: 8, rewrites_data: true, name: "client_ids_and_dedupe" },
    Step { version: 9, rewrites_data: true, name: "canonical_group_ids" },
    Step { version: 10, rewrites_data: false, name: "aux_tables_in_ladder" },
    Step { version: 11, rewrites_data: false, name: "task_lists_sections_events" },
    Step { version: 12, rewrites_data: false, name: "note_blocks_and_pages" },
    Step { version: 13, rewrites_data: false, name: "task_saved_views" },
    Step { version: 14, rewrites_data: false, name: "sender_names_index" },
    Step { version: 15, rewrites_data: false, name: "cloud_folders" },
    Step { version: 16, rewrites_data: false, name: "scheduled_mentions" },
    Step { version: 17, rewrites_data: false, name: "message_links_follow_id" },
    Step { version: 18, rewrites_data: false, name: "drive_files" },
    Step { version: 19, rewrites_data: false, name: "drive_pinned" },
    Step { version: 20, rewrites_data: false, name: "drive_live_files" },
    Step { version: 21, rewrites_data: false, name: "drive_sources" },
    Step { version: 22, rewrites_data: false, name: "drive_known_host" },
    Step { version: 23, rewrites_data: false, name: "contact_book" },
    Step { version: 24, rewrites_data: false, name: "google_copies" },
];

/// Whether step `step` runs for a database found at `user_version` `from`.
#[must_use]
pub fn step_applies(step: i64, from: i64) -> bool {
    from < step || (step == 2 && matches!(from, 3 | 4))
}

/// Whether upgrading from `from` runs a step that rewrites rows.
#[must_use]
pub fn needs_backup(from: i64) -> bool {
    STEPS
        .iter()
        .any(|s| s.rewrites_data && step_applies(s.version, from))
}

/// What one ladder run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    /// `user_version` found inside the write lock.
    pub from: i64,
    /// `user_version` left behind.
    pub to: i64,
    /// The copy written before a data-rewriting step, if one was needed.
    pub backup: Option<PathBuf>,
}

impl MigrationReport {
    /// A report for a database that needed nothing.
    #[must_use]
    pub fn current(version: i64) -> Self {
        Self { from: version, to: version, backup: None }
    }

    /// Whether the ladder changed the version.
    #[must_use]
    pub fn ran(&self) -> bool {
        self.from != self.to
    }
}

/// Where the pre-upgrade copy of `db_path` at version `from` goes: `<file>.v<from>.bak`.
#[must_use]
pub fn backup_path_for(db_path: &Path, from: i64) -> PathBuf {
    let mut name = db_path.as_os_str().to_owned();
    name.push(format!(".v{from}.bak"));
    PathBuf::from(name)
}

/// Whether `file_name` is an upgrade copy of the database named `db_name`, a staging file of one,
/// or a journal SQLite left beside one (`-wal`, `-shm`, `-journal`).
fn is_backup_name(file_name: &str, db_name: &str) -> bool {
    let Some(rest) = file_name
        .strip_prefix(db_name)
        .and_then(|r| r.strip_prefix(".v"))
    else {
        return false;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let Some(tail) = rest[digits..].strip_prefix(".bak") else {
        return false;
    };
    digits > 0 && (matches!(tail, "" | "-wal" | "-shm" | "-journal") || tail.starts_with(".part"))
}

/// Every upgrade copy of `db_path` (and leftover staging files) in its directory.
///
/// # Errors
/// Returns the directory read error; a missing directory has no copies.
pub fn backup_files_for(db_path: &Path) -> Result<Vec<PathBuf>> {
    let Some(db_name) = db_path.file_name().and_then(|n| n.to_str()) else {
        return Ok(Vec::new());
    };
    let dir = match db_path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|n| is_backup_name(n, db_name))
        {
            out.push(entry.path());
        }
    }
    out.sort();
    Ok(out)
}

/// Delete every upgrade copy of `db_path`: they hold the same history as the database.
///
/// # Errors
/// Returns the first removal error after trying every file.
pub fn remove_backups_for(db_path: &Path) -> Result<()> {
    let mut first: Option<anyhow::Error> = None;
    for path in backup_files_for(db_path)? {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound && first.is_none() {
                first = Some(anyhow::Error::from(e).context(format!("{}", path.display())));
            }
        }
    }
    first.map_or(Ok(()), Err)
}

/// Delete the database file `db_path` and its journals, waiting up to a second for short work on
/// it to end (Windows keeps an open file).
///
/// # Errors
/// Returns the removal error; when the database itself could not go, its journals are untouched.
pub fn remove_database(db_path: &Path) -> Result<()> {
    crate::db_keeper::release();
    for suffix in ["", "-wal", "-shm"] {
        let mut path = db_path.as_os_str().to_owned();
        path.push(suffix);
        let mut tries = 10;
        while let Err(e) = std::fs::remove_file(&path) {
            if e.kind() == std::io::ErrorKind::NotFound {
                break;
            }
            tries -= 1;
            if tries == 0 {
                return Err(e).with_context(|| path.to_string_lossy().into_owned());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    Ok(())
}

/// The pre-upgrade copy of `db_path` at version `from`: an existing complete copy is reused
/// (a step that keeps failing must not copy the whole history on every open), otherwise one is
/// written by [`write_backup`].
///
/// # Errors
/// Returns the copy error; the database is not touched.
pub(crate) fn ensure_backup(db_path: &Path, from: i64) -> Result<PathBuf> {
    let target = backup_path_for(db_path, from);
    if target.is_file() {
        return Ok(target);
    }
    write_backup(db_path, from)
}

/// Copy the database file `db_path` to the new file `dest` with the SQLite backup API: a consistent
/// snapshot, WAL content included, safe while the database is in use.
///
/// # Errors
/// Returns the open or copy error; `dest` may then be left incomplete.
pub(crate) fn snapshot_database(db_path: &Path, dest: &Path) -> Result<()> {
    let src = Connection::open_with_flags(
        db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    src.busy_timeout(std::time::Duration::from_millis(5000))?;
    let mut dst = Connection::open(dest)?;
    {
        let backup = rusqlite::backup::Backup::new(&src, &mut dst)?;
        match backup.step(-1)? {
            rusqlite::backup::StepResult::Done => {}
            other => anyhow::bail!("incomplete: {other:?}"),
        }
    }
    dst.query_row("PRAGMA journal_mode = DELETE", [], |r| r.get::<_, String>(0))?;
    Ok(())
}

/// Copy the database file `db_path` to [`backup_path_for`] through a staging file private to this
/// call, from a separate read-only connection in one read transaction (a consistent snapshot,
/// WAL content included, rowids kept for the FTS index). The copy is switched to the `DELETE`
/// journal so opening it later leaves no `-wal`/`-shm` files behind.
fn write_backup(db_path: &Path, from: i64) -> Result<PathBuf> {
    static STAGING_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let target = backup_path_for(db_path, from);
    let mut staging = target.as_os_str().to_owned();
    staging.push(format!(
        ".part-{}-{}",
        std::process::id(),
        STAGING_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let staging = PathBuf::from(staging);
    let context = || format!("backup to {}", staging.display());
    let copied = snapshot_database(db_path, &staging).with_context(context);
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&staging);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&staging, &target) {
        let _ = std::fs::remove_file(&staging);
        return Err(anyhow::Error::from(e).context(context()));
    }
    Ok(target)
}

/// Open the database at `path` and run the ladder (with the backup it needs).
///
/// # Errors
/// Returns the open, backup or migration error; the file is then left as it was.
pub fn migrate_db_file(path: &str) -> Result<MigrationReport> {
    crate::store::MessageStore::open_no_migrate(path)?.migrate()
}

/// Bring the database of account `uin` to [`SCHEMA_VERSION`]. Run once per account activation,
/// off the UI thread, before the account's history is read.
///
/// # Errors
/// Rejects an unsafe account id; otherwise as [`migrate_db_file`].
pub fn prepare_account_db(uin: &str) -> Result<MigrationReport> {
    if !crate::account_manager::is_safe_uin(uin) {
        anyhow::bail!("Thiếu mã tài khoản hiện tại");
    }
    let report = migrate_db_file(&crate::store::db_path_for_account(uin))?;
    if report.ran() {
        crate::logger::log_sync(&format!(
            "store: schema upgraded from v{} to v{} (backup: {})",
            report.from,
            report.to,
            if report.backup.is_some() { "written" } else { "not needed" }
        ));
    }
    Ok(report)
}
