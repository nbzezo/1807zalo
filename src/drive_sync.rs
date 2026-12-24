//! Background upload of chat files to Google Drive: one file at a time, newest first, until
//! nothing waits or something stops it. Where files come from is up to the caller, so the whole
//! run can be tested without Zalo.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};

use crate::drive_backup::{Drive, DRIVE_FULL, RECONNECT};
use crate::drive_store::{self, FileStore, Inbox, Item, Origin, Scope, When};

/// Files in a row that cannot be reached before the run takes the connection as gone.
const MAX_UNREACHABLE: usize = 3;
const DAY_SECS: i64 = 24 * 60 * 60;

/// Why a file could not be fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// Larger than allowed; the size.
    TooLarge(u64),
    /// Zalo no longer has it.
    Gone,
    /// No connection or no session: not the file's fault.
    Offline,
    Other(String),
}

/// Text kept on a file that Zalo no longer has.
pub const EXPIRED: &str = "Tệp đã hết hạn trên Zalo";

/// Fetch a file of at most the given size into the given folder.
pub type Fetch<'a> = dyn Fn(Item, Origin, PathBuf, u64) -> Pin<Box<dyn Future<Output = Result<PathBuf, FetchError>> + 'a>> + 'a;

/// File being uploaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uploading {
    pub msg_id: String,
    pub done: u64,
    pub total: u64,
}

/// One pass over the waiting files of an account.
pub struct Sync<'a> {
    pub drive: &'a Drive,
    pub db: &'a Path,
    pub uin: &'a str,
    /// Private folder for the copies being worked on; emptied before and after.
    pub work: &'a Path,
    /// Current settings and tabs, read again before every file. `None` ends the pass.
    pub settings: &'a dyn Fn() -> Option<(FileStore, Inbox)>,
    /// Upload everything in scope although the settings say later.
    pub all: bool,
    pub cancelled: &'a AtomicBool,
    pub progress: &'a dyn Fn(Option<Uploading>),
}

/// Whether files in scope go up in a pass at `now`, without the user asking.
#[must_use]
pub fn is_due(store: &FileStore, now: i64) -> bool {
    match store.when {
        When::Now => true,
        When::Daily => store.last_run > now || now - store.last_run >= DAY_SECS,
        When::Manual => false,
    }
}

fn next(db: &Path, store: &FileStore, inbox: &Inbox, automatic: bool, now: i64) -> Result<Option<Item>> {
    let conn = drive_store::connect(db)?;
    let choices = drive_store::choices(&conn)?;
    drive_store::next_item(&conn, store, now, &|thread, is_group| {
        if automatic {
            inbox.scope(store, choices.get(thread).copied(), thread, is_group)
        } else {
            Scope::Never
        }
    })
}

/// Whether a pass would have anything to do.
///
/// # Errors
/// Returns the SQLite error.
pub fn has_work(db: &Path, store: &FileStore, inbox: &Inbox, all: bool) -> Result<bool> {
    let now = crate::login::unix_now();
    Ok(next(db, store, inbox, all || is_due(store, now), now)?.is_some()
        || !drive_store::unused(&drive_store::connect(db)?)?.is_empty())
}

impl Sync<'_> {
    /// Upload until nothing waits; the number of files done. A file whose server does not answer
    /// only counts as failed when another one gets through.
    ///
    /// # Errors
    /// Returns a Vietnamese error when no further file can go up: Drive is full, must be
    /// connected again or cannot be reached, or the run was cancelled. A problem of one file is
    /// noted on it instead.
    pub async fn run(&self, fetch: &Fetch<'_>) -> Result<usize> {
        self.clean()?;
        let result = self.pass(fetch).await;
        (self.progress)(None);
        self.clean()?;
        result
    }

    fn clean(&self) -> Result<()> {
        if self.work.exists() {
            std::fs::remove_dir_all(self.work).context("Không dọn được thư mục tạm")?;
        }
        Ok(())
    }

    async fn pass(&self, fetch: &Fetch<'_>) -> Result<usize> {
        let mut done = 0;
        let mut unreachable: Vec<String> = Vec::new();
        self.drop_unused().await?;
        while let Some((store, inbox)) = (self.settings)() {
            let now = crate::login::unix_now();
            let automatic = self.all || is_due(&store, now);
            let Some(item) = next(self.db, &store, &inbox, automatic, now)? else { break };
            std::fs::create_dir_all(self.work).context("Không tạo được thư mục tạm")?;
            let sent = crate::drive_backup::until_cancelled(self.cancelled, self.one(&store, &item, fetch)).await;
            self.clean()?;
            if self.cancelled.load(Ordering::SeqCst) {
                sent?;
                break;
            }
            match sent {
                Ok(true) => {
                    done += 1;
                    let conn = drive_store::connect(self.db)?;
                    for id in unreachable.drain(..) {
                        drive_store::record_failure(&conn, &id, NO_CONNECTION, now, true)?;
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    let reason = crate::local_backup::user_message(&error);
                    let everything = [DRIVE_FULL, RECONNECT].contains(&reason.as_str())
                        || error.chain().any(|cause| cause.is::<reqwest::Error>());
                    let conn = drive_store::connect(self.db)?;
                    let no_answer = reason == NO_CONNECTION;
                    drive_store::record_failure(&conn, &item.msg_id, &reason, now, !everything && !no_answer)?;
                    if no_answer {
                        unreachable.push(item.msg_id);
                    }
                    let everything = everything || unreachable.len() >= MAX_UNREACHABLE;
                    if everything {
                        return Err(error);
                    }
                }
            }
        }
        anyhow::ensure!(unreachable.is_empty(), NO_CONNECTION);
        Ok(done)
    }

    /// `false` when the file is left out without an error of the run.
    async fn one(&self, store: &FileStore, item: &Item, fetch: &Fetch<'_>) -> Result<bool> {
        let report = |done, total| {
            (self.progress)(Some(Uploading { msg_id: item.msg_id.clone(), done, total }));
        };
        report(0, 0);
        let origin = drive_store::origin(&drive_store::connect(self.db)?, &item.msg_id)?;
        let limit = if item.forced { u64::MAX } else { store.limit() };
        let source = match fetch(item.clone(), origin, self.work.to_owned(), limit).await {
            Ok(source) => source,
            Err(FetchError::TooLarge(bytes)) => {
                drive_store::note_size(&drive_store::connect(self.db)?, &item.msg_id, bytes)?;
                return Ok(false);
            }
            Err(FetchError::Gone) => {
                drive_store::give_up(&drive_store::connect(self.db)?, &item.msg_id, EXPIRED)?;
                return Ok(false);
            }
            Err(FetchError::Offline) => anyhow::bail!(NO_CONNECTION),
            Err(FetchError::Other(reason)) => anyhow::bail!(reason),
        };
        let paths = (source.as_path(), self.work);
        drive_store::upload(self.drive, (self.db, self.uin), store, item, paths, self.cancelled, &report).await?;
        Ok(true)
    }

    /// Delete from Drive what only recalled or vanished messages used.
    async fn drop_unused(&self) -> Result<()> {
        let unused = drive_store::unused(&drive_store::connect(self.db)?)?;
        for (id, hash) in unused {
            crate::drive_backup::until_cancelled(self.cancelled, self.drive.delete(&id)).await?;
            drive_store::connect(self.db)?.execute("DELETE FROM drive_files WHERE hash = ?1", [hash])?;
        }
        Ok(())
    }
}

/// A chat file could not be fetched because there is no connection.
pub const NO_CONNECTION: &str = "Chưa kết nối được tới Zalo, sẽ thử lại sau";
