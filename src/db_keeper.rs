//! One idle connection to the active account's database.
//!
//! Every operation opens its own connection. When the last one closes, SQLite copies the journal
//! into the database, syncs the disk and deletes the journal, after each small write. A
//! connection that stays open leaves that to [`checkpoint`] and SQLite's own limit.

use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OpenFlags};

static KEPT: Mutex<Option<(String, Connection)>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<(String, Connection)>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the connection to the database at `path` is open.
pub fn holds(path: &str) -> bool {
    kept().as_ref().is_some_and(|(held, _)| held == path)
}

/// Keep a connection to the existing database at `path`, instead of the one before. Call it
/// under the account storage lock, so that it cannot come between [`release`] and a removal.
/// Without a connection everything works as before, only slower.
pub fn hold(path: &str) {
    let mut kept = kept();
    *kept = None;
    let open = || -> rusqlite::Result<Connection> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(std::time::Duration::ZERO)?;
        conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?;
        Ok(conn)
    };
    *kept = open().ok().map(|conn| (path.to_owned(), conn));
}

/// Close the connection. Needed before the file is removed: Windows refuses that while it is open.
pub fn release() {
    *kept() = None;
}

/// Move the journal into the database and empty it, unless another connection is at work. Bounds
/// what a power cut can lose, and how long deleted text stays in the journal.
pub fn checkpoint() {
    if let Some((_, conn)) = kept().as_ref() {
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
}
