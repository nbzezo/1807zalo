//! Opening a document of a conversation with Google Docs, Sheets or Slides: the copy that is on the
//! user's Drive, else a new one.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use anyhow::{ensure, Context};

use super::drive_files::{fetch_to_share, repaint, DriveFilesEvent};
use super::events::{GuiEvent, GuiTx};
use super::model::videos::Transfer;
use super::worker;
use crate::account_manager::AccountStamp;
use crate::chat::ChatMessage;
use crate::drive_backup::{until_cancelled, Drive, UNREACHABLE};
use crate::drive_store;
use crate::google_copy::{self, GoogleCopy};
use crate::local_backup::CANCELLED;
use crate::session::Session;

const ENDED: &str = "Tác vụ mở tệp kết thúc ngoài dự kiến";

/// What the work behind the cards reports.
#[derive(Debug)]
pub enum GoogleEvent {
    /// The copies of the account, by message.
    Known(std::collections::HashMap<String, GoogleCopy>),
    /// The document of this message was handed to the browser, or could not be. `transfer` is that of
    /// the request.
    Opened { msg_id: String, transfer: Arc<Transfer>, result: Result<GoogleCopy, String> },
    /// The copy went to the trash of Drive.
    Removed { msg_id: String, result: Result<(), String> },
}

/// Handle [`worker::WorkerCmd::OpenWithGoogle`].
pub(crate) async fn open_with_google(
    session: Arc<tokio::sync::Mutex<Session>>,
    tx: GuiTx,
    origin: AccountStamp,
    msg: ChatMessage,
    transfer: Arc<Transfer>,
) {
    let result = show_or_upload(&session, &origin, &msg, &transfer).await.map_err(|error| reason(&error));
    let event = GoogleEvent::Opened { msg_id: msg.id, transfer, result };
    let _ = tx.send(GuiEvent::DriveFiles { uin: origin.uin, event: DriveFilesEvent::Google(event) });
    repaint();
}

/// Why it failed, for the user.
fn reason(error: &anyhow::Error) -> String {
    if format!("{error:#}").contains(UNREACHABLE) {
        return UNREACHABLE.to_owned();
    }
    crate::local_backup::user_message(error)
}

fn database(uin: &str) -> PathBuf {
    PathBuf::from(crate::store::db_path_for_account(uin))
}

/// Read or change the copies of the account `uin` away from the thread that waits.
async fn on_copies<T: Send + 'static>(
    uin: &str,
    work: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    let db = database(uin);
    tokio::task::spawn_blocking(move || work(&drive_store::connect(&db)?)).await.context(ENDED)?
}

/// The connected Google account of `uin`: its Drive and its email.
async fn connected(uin: &str) -> anyhow::Result<(Drive, String)> {
    let uin = uin.to_owned();
    tokio::task::spawn_blocking(move || worker::drive_and_email(&uin)).await.context(ENDED)?
}

async fn show_or_upload(
    session: &tokio::sync::Mutex<Session>,
    origin: &AccountStamp,
    msg: &ChatMessage,
    transfer: &Transfer,
) -> anyhow::Result<GoogleCopy> {
    let uin = origin.uin.as_str();
    let (id, account) = (msg.id.clone(), connected(uin).await);
    let known = on_copies(uin, move |conn| google_copy::find(conn, &id)).await?;
    if let Some(copy) = known {
        let gone = match &account {
            Ok((drive, email)) if *email == copy.account => {
                let there = until_cancelled(transfer.stopped(), drive.has(&copy.file_id)).await;
                ensure!(!transfer.stopped().load(Ordering::SeqCst), CANCELLED);
                matches!(there, Ok(false))
            }
            // Only the browser can tell.
            _ => false,
        };
        if !gone {
            show(origin, &copy)?;
            return Ok(copy);
        }
        let (id, file_id) = (msg.id.clone(), copy.file_id);
        on_copies(uin, move |conn| google_copy::forget(conn, &id, &file_id)).await?;
    }
    let (drive, email) = account?;
    let name = crate::file_forward::file_name(msg).context("Tin nhắn không có tệp")?;
    let dir = crate::history_sync::TempDirGuard::create("1807zalo_google").context("Không ghi được tệp vào máy")?;
    let fetch = async { fetch_to_share(session, origin, msg, &name, dir.path()).await.map_err(anyhow::Error::msg) };
    let path = until_cancelled(transfer.stopped(), fetch).await?;
    let progress = |done, total| {
        if transfer.report(done, total) {
            repaint();
        }
    };
    let copy = google_copy::send(&drive, (uin, &email), &path, &name, transfer.stopped(), &progress).await?;
    let (id, made) = (msg.id.clone(), copy.clone());
    let noted = on_copies(uin, move |conn| google_copy::remember(conn, &id, &made)).await;
    if let Err(error) = noted {
        crate::logger::log_error("google_copies::remember", &format!("{error:#}"));
    }
    show(origin, &copy)?;
    Ok(copy)
}

/// Show `copy` in the browser, unless another account is on screen by now.
fn show(origin: &AccountStamp, copy: &GoogleCopy) -> anyhow::Result<()> {
    if crate::account_manager::active_stamp() != *origin {
        return Ok(());
    }
    let address = copy.address().context("Địa chỉ của tệp trên Google không hợp lệ")?;
    super::desktop::open_external_url(&address).map_err(anyhow::Error::msg)
}

/// Move the copy of the document in `msg_id` to the trash of Drive.
pub(crate) async fn trash_copy(uin: &str, msg_id: &str) -> Result<(), String> {
    let removed = async {
        let id = msg_id.to_owned();
        let Some(copy) = on_copies(uin, move |conn| google_copy::find(conn, &id)).await? else { return Ok(()) };
        let (drive, email) = connected(uin).await?;
        ensure!(email == copy.account, "Tệp nằm trong Google Drive của {}, hãy kết nối lại tài khoản đó", copy.account);
        drive.trash(&copy.file_id).await?;
        let id = msg_id.to_owned();
        on_copies(uin, move |conn| google_copy::forget(conn, &id, &copy.file_id)).await
    };
    removed.await.map_err(|error: anyhow::Error| reason(&error))
}
