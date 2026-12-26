//! Bounded local-history search. Call off the UI thread with the owner's store.
use crate::{
    chat::{ChatMessage, Thread},
    message_model::MessageKind,
    note_message::{is_attachment, MessageImport},
    personal_notes::MessageSource,
    store::MessageStore,
};
use anyhow::{bail, Result};
use rusqlite::{params, OptionalExtension};

pub const SCAN_LIMIT: usize = 512;
pub const RESULT_LIMIT: usize = 48;
const METADATA_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Debug)]
pub struct HistoryCursor {
    timestamp: i64,
    storage_id: String,
    account: String,
    nonce: u64,
    thread: String,
    query: String,
}

#[derive(Clone, Debug)]
pub struct HistoryFile {
    pub source: MessageSource,
    pub sender: String,
    pub timestamp: i64,
    storage_id: String,
}

/// Carries the request identity with every page; a new search starts without a cursor.
#[derive(Clone)]
pub struct LocalFileSearch {
    account: String,
    nonce: u64,
    thread: String,
    query: String,
}

#[derive(Clone)]
pub struct HistoryPage {
    account: String,
    nonce: u64,
    thread: String,
    pub files: Vec<HistoryFile>,
    pub next: Option<HistoryCursor>,
    pub scanned: usize,
}

fn check_owner(store: &MessageStore, account: &str) -> Result<()> {
    if !crate::account_manager::is_safe_uin(account)
        || store
            .backup_account
            .as_deref()
            .is_some_and(|owner| owner != account)
    {
        bail!("Lịch sử không thuộc tài khoản đang chọn.");
    }
    Ok(())
}

fn file_from_row(
    row: &rusqlite::Row<'_>,
    account: &str,
    thread: &str,
) -> Result<Option<HistoryFile>> {
    let raw: Option<String> = row.get(7)?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let metadata: serde_json::Value = if raw.trim().is_empty() {
        serde_json::json!({})
    } else {
        match serde_json::from_str(&raw) {
            Ok(serde_json::Value::Object(object)) => serde_json::Value::Object(object),
            _ => return Ok(None),
        }
    };
    if metadata
        .get("vanished")
        .is_some_and(|value| value != &serde_json::Value::Bool(false))
    {
        return Ok(None);
    }
    let message = ChatMessage {
        id: row.get(0)?,
        client_message_id: row.get(1)?,
        sender: row.get(2)?,
        text: row.get(3)?,
        kind: MessageKind::from_wire_name(&row.get::<_, String>(4)?),
        ts: row.get(5)?,
        link_title: metadata
            .get("link_title")
            .and_then(|value| value.as_str())
            .map(str::to_owned),
        link_src: metadata
            .get("link_src")
            .and_then(|value| value.as_str())
            .map(str::to_owned),
        ..Default::default()
    };
    if !is_attachment(&message) {
        return Ok(None);
    }
    let Ok(import) = MessageImport::new(account, thread, &message, true) else {
        return Ok(None);
    };
    Ok(Some(HistoryFile {
        source: import.source,
        sender: message.sender,
        timestamp: message.ts,
        storage_id: row.get(0)?,
    }))
}

const COLUMNS: &str = "msg_id, COALESCE(cli_msg_id,''),
    CASE WHEN length(CAST(sender_name AS BLOB)) <= 4096 THEN COALESCE(sender_name,'') ELSE '' END,
    CASE WHEN length(CAST(text AS BLOB)) <= 1048576 THEN COALESCE(text,'') ELSE '' END,
    COALESCE(msg_type,''), ts, thread_id,
    CASE WHEN length(CAST(COALESCE(raw_json,'') AS BLOB)) <= ?4
        AND length(CAST(COALESCE(text,'') AS BLOB)) <= 1048576
        THEN COALESCE(raw_json,'') END";

impl LocalFileSearch {
    pub fn new(account: &str, nonce: u64, thread: &str, query: &str) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(account) || thread.trim().is_empty() {
            bail!("Thiếu tài khoản hoặc hội thoại để tìm tệp.");
        }
        Ok(Self {
            account: account.into(),
            nonce,
            thread: thread.into(),
            query: query.trim().to_lowercase(),
        })
    }

    /// Each call examines at most 512 rows and returns at most 48 matches, including sparse pages.
    pub fn page(
        &self,
        store: &MessageStore,
        cursor: Option<&HistoryCursor>,
    ) -> Result<HistoryPage> {
        self.page_cancellable(store, cursor, || false)
    }

    fn page_cancellable(
        &self,
        store: &MessageStore,
        cursor: Option<&HistoryCursor>,
        cancelled: impl Fn() -> bool,
    ) -> Result<HistoryPage> {
        check_owner(store, &self.account)?;
        if cursor.is_some_and(|cursor| {
            cursor.account != self.account
                || cursor.nonce != self.nonce
                || cursor.thread != self.thread
                || cursor.query != self.query
        }) {
            bail!("Lượt tìm tệp đã thay đổi. Hãy tìm lại từ đầu.");
        }
        let sql = format!(
            "SELECT {COLUMNS} FROM messages WHERE thread_id=?1
            AND (?2 IS NULL OR ts < ?2 OR (ts=?2 AND msg_id < ?3))
            ORDER BY ts DESC, msg_id DESC LIMIT {SCAN_LIMIT}"
        );
        let mut statement = store.conn.prepare(&sql)?;
        let mut rows = statement.query(params![
            self.thread,
            cursor.map(|c| c.timestamp),
            cursor.map(|c| c.storage_id.as_str()),
            METADATA_LIMIT
        ])?;
        let mut page = HistoryPage {
            account: self.account.clone(),
            nonce: self.nonce,
            thread: self.thread.clone(),
            files: Vec::new(),
            next: None,
            scanned: 0,
        };
        while let Some(row) = rows.next()? {
            if cancelled() {
                bail!("Đã hủy tìm tệp.");
            }
            page.scanned += 1;
            page.next = Some(HistoryCursor {
                timestamp: row.get(5)?,
                storage_id: row.get(0)?,
                account: self.account.clone(),
                nonce: self.nonce,
                thread: self.thread.clone(),
                query: self.query.clone(),
            });
            if let Some(file) = file_from_row(row, &self.account, &self.thread)? {
                if file
                    .source
                    .display_name
                    .to_lowercase()
                    .contains(&self.query)
                {
                    page.files.push(file);
                }
            }
            if page.files.len() == RESULT_LIMIT {
                return Ok(page);
            }
        }
        if page.scanned < SCAN_LIMIT {
            page.next = None;
        }
        Ok(page)
    }
}

impl HistoryPage {
    /// Re-read SQLite at selection time, then let newer loaded state veto a stale local reference.
    pub fn prepare(
        &self,
        store: &MessageStore,
        account: &str,
        nonce: u64,
        index: usize,
        live_threads: &[Thread],
    ) -> Result<MessageImport> {
        self.read_selection(store, account, nonce, index)?
            .validate_live(account, nonce, live_threads)
    }

    pub fn read_selection(
        &self,
        store: &MessageStore,
        account: &str,
        nonce: u64,
        index: usize,
    ) -> Result<HistorySelection> {
        check_owner(store, account)?;
        if account != self.account || nonce != self.nonce {
            bail!("Lượt chọn tệp không còn hợp lệ. Hãy tìm lại.");
        }
        let selected = self
            .files
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("Tệp không còn trong danh sách."))?;
        let sql = format!(
            "SELECT {COLUMNS} FROM messages WHERE thread_id=?1 AND msg_id=?2 AND ?3 IS NULL"
        );
        let current = store
            .conn
            .query_row(
                &sql,
                params![
                    self.thread,
                    selected.storage_id,
                    Option::<i64>::None,
                    METADATA_LIMIT
                ],
                |row| Ok(file_from_row(row, account, &self.thread)),
            )
            .optional()?
            .transpose()?
            .flatten()
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Chưa xác định được tệp nguồn. Hãy tải lại lịch sử hoặc đồng bộ rồi thử lại."
                )
            })?;
        if current.source.message_id != selected.source.message_id {
            bail!("Định danh tin gốc đã thay đổi. Hãy tìm lại.");
        }
        Ok(HistorySelection {
            account: account.into(),
            nonce,
            thread: self.thread.clone(),
            storage_id: selected.storage_id.clone(),
            current,
        })
    }
}

#[derive(Clone)]
pub struct HistorySelection {
    account: String,
    nonce: u64,
    thread: String,
    storage_id: String,
    current: HistoryFile,
}

impl HistorySelection {
    /// Run against current UI state after the blocking read has returned.
    pub fn validate_live(
        self,
        account: &str,
        nonce: u64,
        live_threads: &[Thread],
    ) -> Result<MessageImport> {
        if account != self.account || nonce != self.nonce {
            bail!("Lượt chọn tệp không còn hợp lệ. Hãy tìm lại.");
        }
        let current = self.current;
        let mut matching_threads = live_threads
            .iter()
            .filter(|thread| thread.id == self.thread);
        if let Some(thread) = matching_threads.next() {
            if matching_threads.next().is_some() {
                bail!("Hội thoại có định danh trùng. Hãy đồng bộ rồi thử lại.");
            }
            let matches: Vec<_> = thread
                .messages
                .iter()
                .filter(|message| {
                    crate::message_navigation::message_matches_reference(
                        message,
                        &current.source.message_id,
                    ) || crate::message_navigation::message_matches_reference(
                        message,
                        &self.storage_id,
                    )
                })
                .collect();
            if matches.len() > 1 {
                bail!("Tin gốc có định danh trùng. Hãy đồng bộ rồi thử lại.");
            }
            if let Some(message) = matches.first() {
                if !is_attachment(message) {
                    bail!("Tin gốc không còn là tệp. Hãy tải lại danh sách.");
                }
                return MessageImport::new(account, &self.thread, message, true);
            }
        }
        Ok(MessageImport {
            account: account.into(),
            source: current.source,
            text: String::new(),
            is_file: true,
        })
    }
}

#[derive(Default)]
pub struct HistoryWork {
    work: crate::note_image_work::ImageWork,
    sequence: u64,
}

#[derive(Clone)]
pub struct HistoryRequest {
    pub account: String,
    pub nonce: u64,
    sequence: u64,
    pub permit: crate::note_image_work::ImagePermit,
}

#[derive(Clone)]
pub enum HistoryJob {
    Catalog {
        loaded: Vec<(String, String)>,
        /// Left out, also when only the store knows them.
        locked: std::collections::HashSet<String>,
    },
    Files {
        search: LocalFileSearch,
        cursor: Option<HistoryCursor>,
    },
    Select {
        page: HistoryPage,
        index: usize,
    },
}

pub enum HistoryReply {
    Catalog(Vec<(String, String)>),
    Files(HistoryPage),
    Selected(HistorySelection),
}

impl HistoryWork {
    pub fn cancel(&mut self) {
        self.work.reset();
    }

    pub fn begin(&mut self, account: &str, nonce: u64) -> HistoryRequest {
        self.work.reset();
        self.sequence = self.sequence.wrapping_add(1);
        HistoryRequest {
            account: account.into(),
            nonce,
            sequence: self.sequence,
            permit: self.work.permit(),
        }
    }

    pub fn accepts(&self, request: &HistoryRequest, account: &str, nonce: u64) -> bool {
        request.account == account
            && request.nonce == nonce
            && request.sequence == self.sequence
            && !request.permit.is_cancelled()
    }
}

impl HistoryJob {
    pub fn execute(self, store: &MessageStore, request: &HistoryRequest) -> Result<HistoryReply> {
        check_owner(store, &request.account)?;
        if request.permit.is_cancelled() {
            bail!("Đã hủy tìm tệp.");
        }
        match self {
            Self::Files { search, cursor } => {
                if search.account != request.account || search.nonce != request.nonce {
                    bail!("Lượt tìm tệp không còn hợp lệ.");
                }
                Ok(HistoryReply::Files(search.page_cancellable(
                    store,
                    cursor.as_ref(),
                    || request.permit.is_cancelled(),
                )?))
            }
            Self::Select { page, index } => Ok(HistoryReply::Selected(page.read_selection(
                store,
                &request.account,
                request.nonce,
                index,
            )?)),
            Self::Catalog { mut loaded, locked } => {
                let mut ids: std::collections::HashSet<String> =
                    loaded.iter().map(|(id, _)| id.clone()).collect();
                for thread in store.all_threads()? {
                    if request.permit.is_cancelled() {
                        bail!("Đã hủy tìm tệp.");
                    }
                    if ids.insert(thread.thread_id.clone()) {
                        loaded.push((thread.thread_id, thread.name));
                    }
                }
                ids.clear();
                loaded.retain(|(id, _)| !id.trim().is_empty() && !locked.contains(id) && ids.insert(id.clone()));
                for (id, name) in &mut loaded {
                    if name.trim().is_empty() {
                        name.clone_from(id);
                    }
                }
                loaded.sort_by(|a, b| {
                    a.1.to_lowercase()
                        .cmp(&b.1.to_lowercase())
                        .then(a.0.cmp(&b.0))
                });
                Ok(HistoryReply::Catalog(loaded))
            }
        }
    }
}
