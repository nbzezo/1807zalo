//! Telegram ↔ Zalo bridge (`--tg-bridge`).
//!
//! Chat with Zalo counterparts entirely from Telegram; Telegram keeps files
//! forever, local disk is only a transfer buffer with a fixed quota.
//!
//! - Zalo → Telegram: hook into the agent poll loop; new messages (+attachments)
//!   download to `data_dir/bridge/<tid>/` then forward via Bot API.
//! - Telegram → Zalo: long-poll updates, filter echo (`via_bridge`), send via
//!   existing Zalo APIs (chunked upload with resume offsets).
//! - `bridge_files` SQLite table maps msg ↔ path ↔ tg_file_id ↔ zalo_url.
//!   Quota LRU evicts files (keeps rows); a lone file bigger than free space
//!   is refused up front.
//!
//! Auth: `TELEGRAM_BOT_TOKEN` env (or `zlite --auth` Keychain in later step);
//! only the user given by `--tg-owner` may control the bridge.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// `"<tg_chat_id>:<zalo_thread_id>,..."` (tg side may be `chat_id/topic_id`).
pub type TopicMap = HashMap<String, String>;

pub fn parse_topic_map(s: &str) -> TopicMap {
    let mut m = TopicMap::new();
    for pair in s.split(',') {
        if let Some((a, b)) = pair.split_once(':') {
            let (a, b) = (a.trim().to_string(), b.trim().to_string());
            if !a.is_empty() && !b.is_empty() {
                m.insert(a, b);
            }
        }
    }
    m
}

pub fn bridge_dir(data_dir: &std::path::Path, thread_id: &str) -> PathBuf {
    // Sanitize thread id for a directory name.
    let safe: String = thread_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    data_dir.join("bridge").join(safe)
}

/// Cache root of account `uin` under `data_dir` (`<data>/accounts/<uin>`), so two accounts never
/// share a conversation folder. `None` for an empty or unsafe uin.
#[must_use]
pub fn account_bridge_root(data_dir: &std::path::Path, uin: &str) -> Option<PathBuf> {
    crate::account_manager::is_safe_uin(uin).then(|| data_dir.join("accounts").join(uin))
}

/// A Telegram file written for upload to Zalo and registered in `bridge_files`.
#[derive(Debug, Clone)]
pub struct StagedUpload {
    pub msg_id: String,
    pub path: PathBuf,
}

/// File name of an upload buffer: the last component of `name` with anything but letters,
/// digits, `.`, `-` and `_` replaced, no leading dot; `file.bin` when nothing is left.
fn upload_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\', ':']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let cleaned = cleaned.trim_start_matches('.');
    if cleaned.is_empty() {
        "file.bin".to_string()
    } else {
        cleaned.to_string()
    }
}

/// Register then write the buffer of Telegram message `tg_message` (chat id, message id) for upload to
/// the Zalo conversation `thread_id`, under `root` (see [`account_bridge_root`]). The row is in
/// progress, so the quota never evicts it, and a conversation delete finds it if the upload never
/// finishes.
///
/// # Errors
/// Returns the quota, SQLite or file error; nothing is left registered or written then.
pub fn stage_tg_upload(
    store: &mut crate::store::MessageStore,
    root: &std::path::Path,
    quota_bytes: u64,
    thread_id: &str,
    tg_message: (i64, i64),
    file_name: &str,
    bytes: &[u8],
) -> Result<StagedUpload> {
    let (tg_chat, tg_msg_id) = tg_message;
    ensure_quota(store, quota_bytes, bytes.len() as u64)?;
    let dir = bridge_dir(root, thread_id);
    std::fs::create_dir_all(&dir)?;
    let staged = StagedUpload {
        msg_id: format!("ztg-{tg_chat}-{tg_msg_id}"),
        path: dir.join(format!("tg_{tg_msg_id}_{}", upload_file_name(file_name))),
    };
    let registered = store.bridge_file_put(&BridgeFile {
        msg_id: staged.msg_id.clone(),
        thread_id: thread_id.to_string(),
        path: staged.path.to_string_lossy().to_string(),
        bytes: bytes.len() as u64,
        done: false,
        last_access: crate::login::unix_now(),
        ..BridgeFile::default()
    })?;
    if !registered {
        anyhow::bail!("hội thoại đã bị xoá trên máy này");
    }
    if let Err(e) = std::fs::write(&staged.path, bytes) {
        let _ = std::fs::remove_file(&staged.path);
        let _ = store.bridge_file_delete(&staged.msg_id);
        return Err(e.into());
    }
    Ok(staged)
}

/// Remove an upload buffer once its upload ended (sent or failed), then its row. A file that
/// cannot be removed keeps its row, so a conversation delete can still clean it.
pub fn finish_tg_upload(store: &mut crate::store::MessageStore, staged: &StagedUpload) {
    match std::fs::remove_file(&staged.path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {
            crate::logger::log_error("tg_bridge::finish_tg_upload", "could not remove an upload buffer");
            return;
        }
    }
    if store.bridge_file_delete(&staged.msg_id).is_err() {
        crate::logger::log_error("tg_bridge::finish_tg_upload", "could not unregister an upload buffer");
    }
}

/// Directories a conversation's registered cache files may be in: its own and, for a group, the
/// legacy prefixed names older versions used before group ids were made canonical.
#[must_use]
pub fn cache_dirs(root: &std::path::Path, thread_id: &str, is_group: bool) -> Vec<PathBuf> {
    let mut dirs = vec![bridge_dir(root, thread_id)];
    if is_group {
        let bare = crate::chat::canonical_group_id(thread_id);
        if !bare.is_empty() {
            for prefix in ["", "g", "G", "g_", "G_", "group_", "group/"] {
                let dir = bridge_dir(root, &format!("{prefix}{bare}"));
                if !dirs.contains(&dir) {
                    dirs.push(dir);
                }
            }
        }
    }
    dirs
}

/// A real directory or file: not a symlink, junction or other reparse point.
fn is_plain(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink()
}

fn is_plain_dir(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && is_plain(&m))
}

/// Path components compared lexically: `.` dropped, `..` refused (`None`), Windows drive
/// prefixes and case folded so `\\?\C:\x` and `c:\x` compare equal.
fn lexical(path: &std::path::Path) -> Option<Vec<String>> {
    use std::path::{Component, Prefix};
    let mut out = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => return None,
            Component::Prefix(p) => out.push(match p.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:", char::from(d).to_ascii_lowercase()),
                _ => p.as_os_str().to_string_lossy().to_lowercase(),
            }),
            Component::RootDir => out.push(String::from("/")),
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                out.push(if cfg!(windows) { s.to_lowercase() } else { s.to_string() });
            }
        }
    }
    Some(out)
}

/// Remove the registered cache files of a deleted conversation. A file counts only when it sits
/// directly in one of [`cache_dirs`] under `root` (the data directory), is a regular file, and
/// `bridge` and that directory are real directories (no link or junction is followed); emptied
/// directories are removed too. The bridge registers paths under the canonical data directory,
/// so dirs under both `root` and its canonical form count. Returns how many files were removed; anything refused or failing
/// is logged and left in place.
pub fn remove_cache_files(root: &std::path::Path, thread_id: &str, is_group: bool, paths: &[String]) -> usize {
    remove_cache_files_in(&[root.to_path_buf()], thread_id, is_group, paths)
}

/// [`remove_cache_files`] for account `uin`: its own cache root (see [`account_bridge_root`])
/// and the shared `data_dir` older versions wrote to. Relative paths resolve against `data_dir`.
pub fn remove_account_cache_files(data_dir: &std::path::Path, uin: &str, thread_id: &str, is_group: bool, paths: &[String]) -> usize {
    let mut roots = vec![data_dir.to_path_buf()];
    roots.extend(account_bridge_root(data_dir, uin));
    remove_cache_files_in(&roots, thread_id, is_group, paths)
}

fn remove_cache_files_in(base: &[PathBuf], thread_id: &str, is_group: bool, paths: &[String]) -> usize {
    let mut roots = Vec::new();
    for root in base {
        if !is_plain_dir(&root.join("bridge")) {
            continue;
        }
        roots.push(root.clone());
        if let Ok(canonical) = std::fs::canonicalize(root) {
            roots.push(canonical);
        }
    }
    if roots.is_empty() {
        if !paths.is_empty() {
            crate::logger::log_error("tg_bridge::remove_cache_files", "bridge directory is not a plain directory; nothing removed");
        }
        return 0;
    }
    let root = &roots[0];
    let dirs: Vec<(PathBuf, Vec<String>)> = roots
        .iter()
        .flat_map(|r| cache_dirs(r, thread_id, is_group))
        .filter_map(|d| lexical(&d).map(|l| (d, l)))
        .collect();
    let mut removed = 0;
    let mut touched: Vec<PathBuf> = Vec::new();
    for raw in paths {
        let candidate = std::path::Path::new(raw);
        let full = if candidate.is_absolute() { candidate.to_path_buf() } else { root.join(candidate) };
        let parent = full.parent().and_then(lexical);
        let Some(dir) = dirs.iter().find(|(_, l)| parent.as_ref() == Some(l)).map(|(d, _)| d) else {
            crate::logger::log_error("tg_bridge::remove_cache_files", "refused a cache path outside the conversation's cache directory");
            continue;
        };
        if !is_plain_dir(dir) {
            crate::logger::log_error("tg_bridge::remove_cache_files", "conversation cache directory is not a plain directory");
            continue;
        }
        let Some(name) = full.file_name().and_then(|n| n.to_str()) else { continue };
        if !is_single_file_name(name) {
            crate::logger::log_error("tg_bridge::remove_cache_files", "refused a cache file name that is not a single plain component");
            continue;
        }
        let target = dir.join(name);
        match std::fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_file() && is_plain(&meta) => match std::fs::remove_file(&target) {
                Ok(()) => {
                    removed += 1;
                    if !touched.contains(dir) {
                        touched.push(dir.clone());
                    }
                }
                Err(_) => crate::logger::log_error("tg_bridge::remove_cache_files", "could not remove a cache file"),
            },
            Ok(_) => crate::logger::log_error("tg_bridge::remove_cache_files", "refused a cache path that is not a regular file"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => crate::logger::log_error("tg_bridge::remove_cache_files", "could not inspect a cache file"),
        }
    }
    for dir in touched {
        match std::fs::read_dir(&dir) {
            Ok(mut entries) => {
                if entries.next().is_none() && is_plain_dir(&dir) && std::fs::remove_dir(&dir).is_err() {
                    crate::logger::log_error("tg_bridge::remove_cache_files", "could not remove an emptied cache directory");
                }
            }
            Err(_) => crate::logger::log_error("tg_bridge::remove_cache_files", "could not list a cache directory"),
        }
    }
    removed
}

/// A file name that stays one plain path component when joined: no separators, no drive or
/// stream marker (`:`), not `.` or `..`.
fn is_single_file_name(name: &str) -> bool {
    use std::path::Component;
    let mut parts = std::path::Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(n)) if n == std::ffi::OsStr::new(name))
        && parts.next().is_none()
        && !name.contains([':', '/', '\\'])
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BridgeFile {
    pub msg_id: String,
    pub thread_id: String,
    pub path: String,
    pub tg_file_id: String,
    pub zalo_url: String,
    pub bytes: u64,
    pub offset: u64,
    pub done: bool,
    pub last_access: i64,
}

/// Ensure `bytes_needed` fit in quota: LRU-evict finished files (oldest
/// `last_access` first) until usage drops to 70%, skipping in-progress ones.
/// Returns Err when even empty quota cannot fit (single file too big).
pub fn ensure_quota(
    store: &mut crate::store::MessageStore,
    quota_bytes: u64,
    bytes_needed: u64,
) -> Result<()> {
    if bytes_needed > quota_bytes {
        anyhow::bail!("file quá lớn cho quota ({bytes_needed} > {quota_bytes} byte)");
    }
    let mut files = store.bridge_files_all()?;
    let mut used: u64 = files.iter().map(|f| f.bytes).sum();
    if used + bytes_needed <= quota_bytes {
        return Ok(());
    }
    files.sort_by_key(|f| f.last_access);
    let target = quota_bytes * 70 / 100;
    for f in files {
        if used + bytes_needed <= target {
            break;
        }
        if !f.done {
            continue; // never evict an in-progress upload
        }
        let _ = std::fs::remove_file(&f.path);
        store.bridge_file_delete(&f.msg_id)?;
        used = used.saturating_sub(f.bytes);
    }
    if used + bytes_needed > quota_bytes {
        anyhow::bail!("quota đầy ngay cả sau khi xả LRU");
    }
    Ok(())
}

/// Minimal Telegram Bot API client (long-poll + send). No extra deps.
#[derive(Clone)]
pub struct TgClient {
    pub base: String,
    pub token: String,
    client: reqwest::Client,
}

impl std::fmt::Debug for TgClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TgClient")
            .field("base", &self.base)
            .field("token", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// Normalize a `reqwest` error for the bridge: request URLs embed the bot token
/// (`/bot<token>/<method>`), so the URL is dropped before the error can be printed.
pub fn bridge_http_error(e: reqwest::Error) -> anyhow::Error {
    anyhow::Error::new(e.without_url())
}

impl TgClient {
    pub fn new(token: &str) -> Result<Self> {
        if token.trim().is_empty() {
            anyhow::bail!("thiếu TELEGRAM_BOT_TOKEN");
        }
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        Ok(Self {
            base: "https://api.telegram.org".into(),
            token: token.trim().to_string(),
            client,
        })
    }

    fn url(&self, method: &str) -> String {
        format!("{}/bot{}/{method}", self.base, self.token)
    }

    pub async fn get_updates(&self, offset: i64, timeout_secs: u64) -> Result<Vec<TgUpdate>> {
        let resp = self
            .client
            .get(self.url("getUpdates"))
            .query(&[("offset", offset.to_string()), ("timeout", timeout_secs.to_string())])
            .send()
            .await
            .map_err(bridge_http_error)?;
        if !resp.status().is_success() {
            anyhow::bail!("telegram getUpdates HTTP {}", resp.status());
        }
        let v: serde_json::Value = resp.json().await.map_err(bridge_http_error)?;
        if v.get("ok").and_then(|o| o.as_bool()) != Some(true) {
            anyhow::bail!("telegram getUpdates ok=false");
        }
        let out = v
            .get("result")
            .and_then(|r| r.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|u| serde_json::from_value::<TgUpdate>(u.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        Ok(out)
    }

    /// Create a forum topic, returns topic id. Requires supergroup with forum enabled.
    pub async fn create_topic(&self, chat: &str, name: &str) -> Result<i64> {
        let resp = self
            .client
            .post(self.url("createForumTopic"))
            .json(&serde_json::json!({"chat_id": chat, "name": name}))
            .send()
            .await
            .map_err(bridge_http_error)?;
        let v: serde_json::Value = resp.json().await.map_err(bridge_http_error)?;
        v.pointer("/result/message_thread_id")
            .and_then(|m| m.as_i64())
            .ok_or_else(|| anyhow::anyhow!("createForumTopic failed: {}", v.to_string().chars().take(200).collect::<String>()))
    }

}


/// Outbound Telegram job — queued to preserve order + survive rate-limits.
/// Album grouping (PR2) batches adjacent photo jobs before flushing.
#[derive(Debug, Clone)]
pub enum TgJob {
    Text {
        chat: String,
        thread: Option<i64>,
        text: String,
        reply_to: Option<i64>,
    },
    File {
        chat: String,
        thread: Option<i64>,
        path: String,
        caption: String,
        is_photo: bool,
    },
}

impl TgJob {
    fn key(&self) -> String {
        match self {
            TgJob::Text { chat, thread, .. } => format!("{chat}:{}", thread.unwrap_or(0)),
            TgJob::File { chat, thread, .. } => format!("{chat}:{}", thread.unwrap_or(0)),
        }
    }
}

/// Serial sender: 1 worker, FIFO per chat+thread, retry with backoff on 429/5xx.
/// Returned TG msg ids in order (0 = failed after retries, logged not lost silently).
pub async fn flush_queue(tg: &TgClient, jobs: Vec<TgJob>, dry_run: bool) -> Vec<i64> {
    use std::collections::HashMap;
    // Group preserving first-seen order.
    let mut order: Vec<String> = Vec::new();
    let mut by_key: HashMap<String, Vec<TgJob>> = HashMap::new();
    for j in jobs {
        let k = j.key();
        if !by_key.contains_key(&k) {
            order.push(k.clone());
        }
        by_key.entry(k).or_default().push(j);
    }
    let mut out = Vec::new();
    for k in order {
        let list = by_key.remove(&k).unwrap_or_default();
        for job in list {
            let r = send_job_with_retry(tg, &job, dry_run).await;
            match r {
                Ok(mid) => out.push(mid),
                Err(e) => {
                    eprintln!("[bridge] tg send FAIL {k}: {e}");
                    out.push(0);
                }
            }
        }
    }
    out
}

/// Whether a failed Telegram send is worth another try: a busy server, or a request the network
/// lost. The bot may then post twice, which beats a message that never shows up.
pub fn send_retryable(e: &anyhow::Error) -> bool {
    let s = e.to_string();
    ["429", "500", "502", "503", "timeout"].iter().any(|code| s.contains(code))
        || e.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_request() || e.is_timeout())
}

async fn send_job_with_retry(tg: &TgClient, job: &TgJob, dry_run: bool) -> Result<i64> {
    if dry_run {
        match job {
            TgJob::Text { chat, thread, text, .. } => {
                println!("[bridge dry] TG.send chat={chat} topic={thread:?} :: {}", text.chars().take(80).collect::<String>());
            }
            TgJob::File { chat, thread, path, caption, .. } => {
                println!("[bridge dry] TG.sendFile chat={chat} topic={thread:?} {path} :: {caption}");
            }
        }
        return Ok(-1);
    }
    let mut wait_ms = 1000u64;
    for attempt in 0..5 {
        let r = match job {
            TgJob::Text { chat, thread, text, reply_to } => {
                tg.send_text(chat, *thread, text, *reply_to).await
            }
            TgJob::File { chat, thread, path, caption, is_photo } => {
                tg.send_file(chat, *thread, std::path::Path::new(path), caption, *is_photo)
                    .await
                    .map(|(mid, _)| mid)
            }
        };
        match r {
            Ok(mid) => return Ok(mid),
            Err(e) => {
                let retryable = send_retryable(&e);
                if !retryable || attempt == 4 {
                    return Err(e);
                }
                tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
                wait_ms = (wait_ms * 2).min(16_000);
            }
        }
    }
    unreachable!()
}

impl TgClient {
    /// True if chat is a forum supergroup (topics available).
    pub async fn is_forum(&self, chat: &str) -> bool {
        let resp = match self.client.get(self.url("getChat")).query(&[("chat_id", chat)]).send().await {
            Ok(r) => r,
            Err(_) => return false,
        };
        let v: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
        v.pointer("/result/is_forum").and_then(|b| b.as_bool()).unwrap_or(false)
    }

    pub async fn send_text(&self, chat: &str, thread: Option<i64>, text: &str, reply_to: Option<i64>) -> Result<i64> {
        let mut body = serde_json::json!({"chat_id": chat, "text": text});
        if let Some(t) = thread {
            body["message_thread_id"] = t.into();
        }
        if let Some(r) = reply_to {
            body["reply_parameters"] = serde_json::json!({"message_id": r});
        }
        let resp = self.client.post(self.url("sendMessage")).json(&body).send().await.map_err(bridge_http_error)?;
        Self::msg_id(&resp.json::<serde_json::Value>().await.map_err(bridge_http_error)?)
    }

    /// Guess MIME from extension (offline-safe, no extra deps).
    pub fn guess_mime(path: &std::path::Path) -> String {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "mp4" => "video/mp4",
            "pdf" => "application/pdf",
            "zip" => "application/zip",
            _ => "application/octet-stream",
        }
        .to_string()
    }

    /// Hand-built multipart/form-data (avoids reqwest `multipart` feature).
    fn multipart_body(
        boundary: &str,
        fields: &[(&str, &str)],
        file_field: &str,
        fname: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Vec<u8> {
        let mut b = Vec::with_capacity(bytes.len() + 512);
        for (k, v) in fields {
            b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
        }
        b.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{fname}\"\r\nContent-Type: {mime}\r\n\r\n").as_bytes(),
        );
        b.extend_from_slice(bytes);
        b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        b
    }

    pub async fn send_file(
        &self,
        chat: &str,
        thread: Option<i64>,
        path: &std::path::Path,
        caption: &str,
        is_photo: bool,
    ) -> Result<(i64, String)> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("đọc file bridge {}", path.display()))?;
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file.bin")
            .to_string();
        let mime = Self::guess_mime(path);
        let boundary = format!("zlite{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        let mut fields = vec![("chat_id", chat), ("caption", caption)];
        let thread_s;
        if let Some(t) = thread {
            thread_s = t.to_string();
            fields.push(("message_thread_id", &thread_s));
        }
        let body = Self::multipart_body(
            &boundary,
            &fields,
            if is_photo { "photo" } else { "document" },
            &fname,
            &mime,
            &bytes,
        );
        let method = if is_photo { "sendPhoto" } else { "sendDocument" };
        let resp = self
            .client
            .post(self.url(method))
            .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
            .body(body)
            .send()
            .await
            .map_err(bridge_http_error)?;
        let v: serde_json::Value = resp.json().await.map_err(bridge_http_error)?;
        let mid = Self::msg_id(&v)?;
        let fid = v
            .pointer("/result/photo/2/file_id")
            .or_else(|| v.pointer("/result/photo/0/file_id"))
            .or_else(|| v.pointer("/result/document/file_id"))
            .and_then(|f| f.as_str())
            .unwrap_or("")
            .to_string();
        Ok((mid, fid))
    }

    fn msg_id(v: &serde_json::Value) -> Result<i64> {
        v.get("ok")
            .and_then(|o| o.as_bool())
            .filter(|&o| o)
            .ok_or_else(|| anyhow::anyhow!("telegram ok=false: {}", v.to_string().chars().take(200).collect::<String>()))?;
        v.get("result")
            .and_then(|r| r.get("message_id"))
            .and_then(|m| m.as_i64())
            .ok_or_else(|| anyhow::anyhow!("telegram: missing message_id"))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TgUpdate {
    #[serde(default)]
    pub update_id: i64,
    pub message: Option<TgMessage>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TgReplyTo {
    #[serde(default)]
    pub message_id: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TgMessage {
    #[serde(default)]
    pub message_id: i64,
    /// Forum topic the message was written in.
    #[serde(default)]
    pub message_thread_id: Option<i64>,
    #[serde(default)]
    pub reply_to_message: Option<TgReplyTo>,
    #[serde(default)]
    pub chat: TgChat,
    #[serde(default)]
    pub from: Option<TgUser>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub caption: String,
    pub photo: Option<Vec<TgPhoto>>,
    pub document: Option<TgDoc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TgChat {
    #[serde(default)]
    pub id: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TgUser {
    #[serde(default)]
    pub id: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TgPhoto {
    #[serde(default)]
    pub file_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TgDoc {
    #[serde(default)]
    pub file_id: String,
    #[serde(default)]
    pub file_name: String,
}

/// Split `"<chat>[/<topic>]..."` key into chat id + optional topic.
pub fn split_tg_target(key: &str) -> (String, Option<i64>) {
    if let Some((c, t)) = key.split_once('/') {
        (c.to_string(), t.parse::<i64>().ok())
    } else {
        (key.to_string(), None)
    }
}

/// The Zalo conversation paired with a Telegram message: its `chat/topic` first, then the chat.
pub fn paired_thread<'a>(map: &'a TopicMap, msg: &TgMessage) -> Option<&'a String> {
    msg.message_thread_id
        .and_then(|topic| map.get(&format!("{}/{topic}", msg.chat.id)))
        .or_else(|| map.get(&msg.chat.id.to_string()))
}

/// What happened to one Telegram update on its way to Zalo (E7/W4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TgOutcome {
    /// Sent to Zalo.
    Delivered,
    /// Nothing to send (not the owner, no paired thread, empty, seen before, dry run).
    Skipped,
    /// Sending to Zalo failed; it is tried again.
    Failed,
}

/// A failing update is given up after this many attempts so the bridge cannot stall forever.
/// A given-up update is only logged and stepped over by the offset; it is never marked seen,
/// so the seen markers keep meaning "reached Zalo".
pub const TG_MAX_ATTEMPTS: u32 = 5;

/// Outcome of one update from what was tried. `attachment` is `Some(sent)` when an attachment
/// was asked for: then only the attachment counts, and its caption is never sent on its own
/// (a failed attachment is a failed update, retried). `text` is `Some(sent)` when a text send
/// was made instead.
pub fn tg_send_outcome(attachment: Option<bool>, text: Option<bool>) -> TgOutcome {
    match (attachment, text) {
        (Some(true), _) | (None, Some(true)) => TgOutcome::Delivered,
        (Some(false), _) | (None, Some(false)) => TgOutcome::Failed,
        (None, None) => TgOutcome::Skipped,
    }
}

/// Where the bridge keeps its Telegram → Zalo progress (the `__bridge` KV of the history DB).
pub trait TgCheckpoint {
    /// Read one key; `Ok(None)` when it was never written, `Err` when the read failed.
    ///
    /// # Errors
    /// Returns the storage error.
    fn read(&self, key: &str) -> Result<Option<String>>;
    /// Write one key durably.
    ///
    /// # Errors
    /// Returns the storage error.
    fn write(&mut self, key: &str, value: &str) -> Result<()>;
}

impl TgCheckpoint for crate::store::MessageStore {
    fn read(&self, key: &str) -> Result<Option<String>> {
        self.thread_kv_get_checked("__bridge", key)
    }

    fn write(&mut self, key: &str, value: &str) -> Result<()> {
        self.thread_kv_set("__bridge", key, value)
    }
}

const TG_OFFSET_KEY: &str = "tg_offset";

fn tg_seen_key(key: &str) -> String {
    format!("tgseen-{key}")
}

/// Telegram → Zalo progress, settled one update at a time (E7/W4).
///
/// Each delivered update is marked seen in the checkpoint before anything else happens, and the
/// `getUpdates` offset moves (in the checkpoint first, then in memory) only over a leading run
/// of settled updates of the current batch: a failure holds it, so Telegram sends that update
/// and the ones after it again, and the seen markers stop a second send of those already
/// delivered. A stop between two updates therefore loses nothing. A dry run never moves the
/// offset (moving it would confirm the updates to Telegram) and writes nothing; it only
/// remembers in memory which updates it has already shown.
#[derive(Debug, Default)]
pub struct TgProgress {
    offset: i64,
    held: bool,
    dry_run: bool,
    attempts: HashMap<String, u32>,
    delivered: HashSet<String>,
    previewed: HashSet<i64>,
}

impl TgProgress {
    /// Start from the saved offset. A dry run without a checkpoint starts at 0.
    ///
    /// # Errors
    /// Returns the read error, or an error for a saved offset that is not a number: the bridge
    /// must not guess where it stopped.
    pub fn load(store: Option<&dyn TgCheckpoint>, dry_run: bool) -> Result<Self> {
        let saved = match store {
            Some(store) => store.read(TG_OFFSET_KEY)?,
            None => None,
        };
        let offset = match saved {
            Some(v) => v
                .trim()
                .parse::<i64>()
                .with_context(|| format!("tg_offset hỏng: {v:?}"))?,
            None => 0,
        };
        Ok(Self { offset, dry_run, ..Default::default() })
    }

    /// The offset to ask `getUpdates` for.
    pub fn offset(&self) -> i64 {
        self.offset
    }

    /// A new `getUpdates` batch starts: nothing is held yet.
    pub fn begin_batch(&mut self) {
        self.held = false;
    }

    /// True when this update must not be sent again: already delivered (checkpoint or this
    /// run), or already shown by this dry run.
    ///
    /// # Errors
    /// Returns the read error; the caller then treats the update as failed rather than guess.
    pub fn already_handled(
        &self,
        store: Option<&dyn TgCheckpoint>,
        update_id: i64,
        key: &str,
    ) -> Result<bool> {
        if self.dry_run && self.previewed.contains(&update_id) {
            return Ok(true);
        }
        if key.is_empty() {
            return Ok(false);
        }
        if self.delivered.contains(key) {
            return Ok(true);
        }
        match store {
            Some(store) => Ok(store.read(&tg_seen_key(key))?.is_some()),
            None => Ok(false),
        }
    }

    /// Settle one update, in arrival order, writing what it changes at once. Returns true when
    /// the update was given up after [`TG_MAX_ATTEMPTS`] failures.
    ///
    /// # Errors
    /// Returns the write error; the offset is then held for the rest of the batch, so the
    /// update comes back rather than being stepped over unrecorded.
    pub fn settle(
        &mut self,
        store: Option<&mut dyn TgCheckpoint>,
        update_id: i64,
        key: &str,
        outcome: TgOutcome,
    ) -> Result<bool> {
        if self.dry_run {
            self.previewed.insert(update_id);
            return Ok(false);
        }
        let mut store = store;
        let mut gave_up = false;
        let settled = match outcome {
            TgOutcome::Delivered => {
                self.attempts.remove(key);
                if !key.is_empty() {
                    self.delivered.insert(key.to_string());
                    if let Err(e) = Self::write_to(&mut store, &tg_seen_key(key), "1") {
                        self.held = true;
                        return Err(e);
                    }
                }
                true
            }
            TgOutcome::Skipped => true,
            TgOutcome::Failed => {
                let tries = self.attempts.entry(key.to_string()).or_insert(0);
                *tries += 1;
                if *tries >= TG_MAX_ATTEMPTS {
                    self.attempts.remove(key);
                    gave_up = true;
                    true
                } else {
                    false
                }
            }
        };
        if !settled {
            self.held = true;
        }
        if self.held {
            return Ok(gave_up);
        }
        let next = self.offset.max(update_id.saturating_add(1));
        if next != self.offset {
            if let Err(e) = Self::write_to(&mut store, TG_OFFSET_KEY, &next.to_string()) {
                self.held = true;
                return Err(e);
            }
            self.offset = next;
        }
        Ok(gave_up)
    }

    fn write_to(store: &mut Option<&mut dyn TgCheckpoint>, key: &str, value: &str) -> Result<()> {
        match store {
            Some(store) => store.write(key, value),
            None => anyhow::bail!("không mở được kho lưu tiến độ cầu Telegram"),
        }
    }
}

/// Read `--tg-owner` (`None` when the option is absent). A dry run may leave it out and gets `0`.
///
/// # Errors
/// Returns a user-facing reason when the owner is missing or is not a positive user ID.
pub fn parse_owner(raw: Option<&str>, dry_run: bool) -> Result<i64> {
    match raw {
        None if dry_run => Ok(0),
        None => anyhow::bail!("--tg-bridge yêu cầu --tg-owner <telegram_user_id>, để người khác không gửi được tin Zalo thay bạn"),
        Some(raw) => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .with_context(|| format!("--tg-owner phải là ID người dùng Telegram (số dương), không phải \"{raw}\"")),
    }
}

/// Whether the bridge handles a Telegram message from `sender`. Without an owner nobody may
/// control it, except in a dry run, which sends nothing.
#[must_use]
pub fn owner_allows(owner_id: i64, sender: Option<i64>, dry_run: bool) -> bool {
    if owner_id > 0 {
        sender == Some(owner_id)
    } else {
        dry_run
    }
}

/// Bridge loop. Cache paths are registered under the canonical data directory, so deleting a
/// conversation finds them whatever relative form `--data-dir` had. Runs until Ctrl-C;
/// `dry_run` logs without sending either way.
#[allow(clippy::too_many_arguments)]
pub async fn run_bridge_loop_full(
    session: crate::session::Session,
    db_path: String,
    data_dir: PathBuf,
    quota_bytes: u64,
    topic_map: TopicMap,
    owner_id: i64,
    dry_run: bool,
    media: bool,
) -> Result<()> {
    if owner_id <= 0 && !dry_run {
        anyhow::bail!("cầu Telegram cần ID chủ hợp lệ (--tg-owner)");
    }
    let data_dir = std::fs::canonicalize(&data_dir).unwrap_or(data_dir);
    let account_root = account_bridge_root(&data_dir, session.login.as_ref().map_or("", |l| l.uin.as_str()));
    let media = media && account_root.is_some();
    if account_root.is_none() {
        eprintln!("[bridge] no signed-in account: file transfer off");
    }
    let cache_root = account_root.unwrap_or_else(|| data_dir.clone());
    let token = std::env::var("TELEGRAM_BOT_TOKEN")
        .unwrap_or_default();
    if token.trim().is_empty() && !dry_run {
        anyhow::bail!("thiếu TELEGRAM_BOT_TOKEN (hoặc chạy --dry-run để test không gửi)");
    }
    let tg = TgClient { base: "https://api.telegram.org".into(), token, client: reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build()? };
    let mut threads = crate::chat::load_threads_cache();
    if dry_run {
        match crate::store::MessageStore::open_read_only(&db_path) {
            Ok(store) => {
                if let Err(e) = store.hydrate_threads(&mut threads, 50) {
                    eprintln!("[bridge dry] history read failed: {e}");
                }
            }
            Err(e) => eprintln!("[bridge dry] history not opened read-only: {e}"),
        }
    } else {
        crate::store::load_history_into_threads(&db_path, &mut threads, 50);
    }
    let mut state = crate::chat::PollState::default();
    let mut seen: HashSet<String> = HashSet::new();
    for th in &threads {
        for m in &th.messages {
            seen.insert(m.id.clone());
        }
    }
    let mut progress = {
        let store = open_bridge_store(&db_path, dry_run);
        if let Err(e) = &store {
            if !dry_run {
                anyhow::bail!("không mở được kho lưu của cầu: {e}");
            }
        }
        let checkpoint = store.as_ref().ok().map(|s| &**s);
        match TgProgress::load(checkpoint, dry_run) {
            Ok(progress) => progress,
            Err(e) if dry_run => {
                eprintln!("[bridge dry] saved offset not read: {e}");
                TgProgress::load(None, true)?
            }
            Err(e) => return Err(e),
        }
    };
    println!("[bridge] start: {} pairs, quota {}MB{}",
        topic_map.len(), quota_bytes / 1024 / 1024, if dry_run { " [dry-run]" } else { "" });
    let mut topic_map = topic_map;
    {
        let guesses: Vec<(String, String)> = topic_map
            .iter()
            .filter(|(k, _)| !k.contains('/'))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (chat, ztid) in guesses {
            let tname = threads.iter().find(|t| t.id == ztid).map(|t| t.name.clone()).unwrap_or_else(|| ztid.clone());
            if dry_run {
                println!("[bridge dry] would ensure topic in {chat} for '{tname}'");
                continue;
            }
            // shortcut: a remembered topic deleted in Telegram is not made again, name another one
            // with `chat/topic` in --tg-map.
            let topic_key = format!("topic-{chat}-{ztid}");
            let known = crate::store::MessageStore::open(&db_path)
                .ok()
                .and_then(|store| store.thread_kv_get("__bridge", &topic_key));
            if let Some(tid) = known {
                topic_map.remove(&chat);
                topic_map.insert(format!("{chat}/{tid}"), ztid);
                continue;
            }
            if !tg.is_forum(&chat).await {
                eprintln!("[bridge] chat {chat} is not a forum supergroup — tạo topic thất bại; hãy bật Topics trong group settings hoặc map tới topic có sẵn chat/topic");
                continue;
            }
            let short: String = tname.chars().take(100).collect();
            match tg.create_topic(&chat, &short).await {
                Ok(tid) => {
                    println!("[bridge] created topic {tid} in {chat} for '{tname}'");
                    let saved = crate::store::MessageStore::open(&db_path)
                        .and_then(|mut store| store.thread_kv_set("__bridge", &topic_key, &tid.to_string()));
                    if let Err(e) = saved {
                        eprintln!("[bridge] topic {tid} not remembered, the next start makes another: {e}");
                    }
                    topic_map.remove(&chat);
                    topic_map.insert(format!("{chat}/{tid}"), ztid);
                }
                Err(e) => eprintln!("[bridge] create topic FAIL {chat}: {e}"),
            }
        }
    }
    // Reverse map: zalo tid -> tg target, built after the topics above exist.
    let rev: HashMap<String, String> =
        topic_map.iter().map(|(tg, zt)| (zt.clone(), tg.clone())).collect();
    loop {
        let mut st = state.clone();
        let mut th = threads.clone();
        let polled = if dry_run {
            crate::chat::poll_new_messages_without_saving(&session, &mut st, &mut th).await
        } else {
            crate::chat::poll_new_messages(&session, &mut st, &mut th).await
        };
        if polled.is_ok() {
            state = st;
            let before: HashSet<String> = threads
                .iter()
                .flat_map(|t| t.messages.iter().map(|m| m.id.clone()))
                .collect();
            threads = th;
            // Collect one batch, then flush once to preserve order (tgQueue).
            let mut batch: Vec<(String, String, Vec<TgJob>)> = Vec::new();
            for t in threads.clone() {
                let Some(target) = rev.get(&t.id) else { continue };
                for m in t.messages.iter().filter(|m| {
                    !before.contains(&m.id) && !m.id.starts_with("local_") && !m.id.starts_with("tgzalo-")
                }) {
                    seen.insert(m.id.clone());
                    if dry_run {
                        println!("[bridge dry] Z->TG {} :: {}: {}", t.name, m.sender, m.text.chars().take(60).collect::<String>());
                        continue;
                    }
                    if let Ok(mut store) = crate::store::MessageStore::open(&db_path) {
                        let mut jobs = forward_zalo_to_tg(&mut store, &cache_root, quota_bytes, target, &t, m, media).await;
                        if let Err(e) = &jobs {
                            eprintln!("[bridge] Z->TG file of {} not fetched, sending its text: {e}", m.id);
                            jobs = forward_zalo_to_tg(&mut store, &cache_root, quota_bytes, target, &t, m, false).await;
                        }
                        match jobs {
                            Ok(jobs) => {
                                if !jobs.is_empty() {
                                    batch.push((t.id.clone(), m.id.clone(), jobs));
                                }
                            }
                            Err(e) => eprintln!("[bridge] Z->TG build {} FAIL: {e}", m.id),
                        }
                    }
                }
            }
            if !batch.is_empty() {
                let all: Vec<TgJob> = batch.iter().flat_map(|(_, _, js)| js.clone()).collect();
                if dry_run {
                    println!("[bridge dry] flush {} jobs (skipped)", all.len());
                } else {
                    let mids = flush_queue(&tg, all, false).await;
                    // Record echo-guard mappings in send order.
                    if let Ok(mut store) = crate::store::MessageStore::open(&db_path) {
                        let mut k = 0usize;
                        for (tid, mid0, jobs) in &batch {
                            let (chat, _topic) = split_tg_target(rev.get(tid).map(String::as_str).unwrap_or(""));
                            for _ in jobs {
                                if k < mids.len() && mids[k] > 0 {
                                    let _ = store.bridge_sent_put(&format!("{chat}:{}", mids[k]), mid0);
                                    println!("[bridge] Z->TG {mid0} mid={}", mids[k]);
                                }
                                k += 1;
                            }
                        }
                    }
                }
            }
            if !dry_run {
                crate::chat::save_threads_cache(&threads);
            }
        }
        let mut bridge_store = match open_bridge_store(&db_path, dry_run) {
            Ok(store) => Some(store),
            Err(e) if dry_run => {
                eprintln!("[bridge dry] progress store not opened read-only: {e}");
                None
            }
            Err(e) => {
                eprintln!("[bridge] progress store not opened, Telegram poll skipped: {e}");
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                continue;
            }
        };
        match tg.get_updates(progress.offset(), 25).await {
            Ok(updates) => {
                progress.begin_batch();
                for u in updates {
                    let update_id = u.update_id;
                    let (key, outcome) = 'one: {
                    let Some(msg) = u.message else { break 'one (String::new(), TgOutcome::Skipped) };
                    // owner gate
                    if !owner_allows(owner_id, msg.from.as_ref().map(|f| f.id), dry_run) {
                        break 'one (String::new(), TgOutcome::Skipped);
                    }
                    // echo guard: our own forwarded messages start with sender line? We tag via caption; skip text starting with our marker is fragile — instead track sent ids in KV.
                    let key = format!("{}:{}", msg.chat.id, msg.message_id);
                    let checkpoint = bridge_store.as_ref().map(|s| &**s as &dyn TgCheckpoint);
                    match progress.already_handled(checkpoint, update_id, &key) {
                        Ok(true) => break 'one (key, TgOutcome::Skipped),
                        Ok(false) => {}
                        Err(e) => {
                            eprintln!("[bridge] TG->Z {key} seen check failed: {e}");
                            break 'one (key, TgOutcome::Failed);
                        }
                    }
                    let Some(ztid) = paired_thread(&topic_map, &msg) else { break 'one (key, TgOutcome::Skipped) };
                    let body = if !msg.text.trim().is_empty() { msg.text.clone() } else if !msg.caption.trim().is_empty() { msg.caption.clone() } else { String::new() };
                    // attachments: download tg file → buffer → Zalo send_attachment
                    let mut attachment: Option<bool> = None;
                    let mut text_sent: Option<bool> = None;
                    let wants_media = media && (msg.photo.is_some() || msg.document.is_some()) && !dry_run;
                    if wants_media {
                        attachment = Some(false);
                        // need file_path: getFile
                        let fid = msg.photo.as_ref().and_then(|p| p.last()).map(|p| p.file_id.clone())
                            .or_else(|| msg.document.as_ref().map(|d| d.file_id.clone()))
                            .unwrap_or_default();
                        let fname = msg.document.as_ref().map(|d| if d.file_name.is_empty() { "file.bin".to_string() } else { d.file_name.clone() }).unwrap_or_else(|| "photo.jpg".to_string());
                        if !fid.is_empty() {
                            if let Ok(resp) = tg.client.get(tg.url("getFile")).query(&[("file_id", fid.as_str())]).send().await {
                                if let Ok(v) = resp.json::<serde_json::Value>().await {
                                    if let Some(fp) = v.pointer("/result/file_path").and_then(|p| p.as_str()) {
                                        let durl = format!("https://api.telegram.org/file/bot{}/{}", tg.token, fp);
                                        if let Ok(by) = tg.client.get(&durl).send().await.and_then(reqwest::Response::error_for_status) {
                                            if let Ok(bytes) = by.bytes().await {
                                                // quota check via temp store handle
                                                if let Ok(mut store) = crate::store::MessageStore::open(&db_path) {
                                                    match stage_tg_upload(&mut store, &cache_root, quota_bytes, ztid, (msg.chat.id, msg.message_id), &fname, &bytes) {
                                                        Ok(staged) => {
                                                            let th = threads.iter().find(|t| &t.id == ztid);
                                                            let is_group = th.map(|t| t.is_group).unwrap_or(false);
                                                            let cap = body.clone();
                                                            match crate::chat::send_attachment(&session, ztid, is_group, &staged.path, &cap).await {
                                                                Ok(_) => {
                                                                    println!("[bridge] TG->Z file {} ok", msg.message_id);
                                                                    attachment = Some(true);
                                                                }
                                                                Err(e) => eprintln!("[bridge] TG->Z file FAIL: {e}"),
                                                            }
                                                            finish_tg_upload(&mut store, &staged);
                                                        }
                                                        Err(e) => eprintln!("[bridge] TG->Z file not staged: {e}"),
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if attachment.is_none() && !body.trim().is_empty() && !dry_run {
                        let th = threads.iter().find(|t| &t.id == ztid);
                        let is_group = th.map(|t| t.is_group).unwrap_or(false);
                        let res = if is_group {
                            crate::chat::send_group_message(&session, ztid, &body).await
                        } else {
                            crate::chat::send_message(&session, ztid, &body).await
                        };
                        match res {
                            Ok(_) => {
                                println!("[bridge] TG->Z text {} ok", msg.message_id);
                                text_sent = Some(true);
                            }
                            Err(e) => {
                                eprintln!("[bridge] TG->Z text FAIL: {e}");
                                text_sent = Some(false);
                            }
                        }
                    }
                    if dry_run {
                        println!("[bridge dry] TG->Z chat={} topic={:?} :: {}", msg.chat.id, msg.message_thread_id, body.chars().take(80).collect::<String>());
                    }
                    (key, tg_send_outcome(attachment, text_sent))
                    };
                    let checkpoint = bridge_store.as_mut().map(|s| &mut **s as &mut dyn TgCheckpoint);
                    match progress.settle(checkpoint, update_id, &key, outcome) {
                        Ok(true) => eprintln!("[bridge] TG->Z {key} given up after {TG_MAX_ATTEMPTS} attempts, skipped by offset"),
                        Ok(false) => {}
                        Err(e) => eprintln!("[bridge] TG->Z {key} progress not saved, offset held: {e}"),
                    }
                }
            }
            Err(e) => eprintln!("[bridge] tg poll: {e}"),
        }
        if dry_run {
            eprintln!("[bridge dry] tick ok (tg poll attempted, no sends, offset kept)");
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    }
}

/// The bridge's progress store: read-only for a dry run, which must write nothing.
fn open_bridge_store(db_path: &str, dry_run: bool) -> Result<Box<dyn TgCheckpoint>> {
    if dry_run {
        let store = crate::store::MessageStore::open_read_only(db_path)?;
        Ok(Box::new(ReadOnlyCheckpoint::new(store)?))
    } else {
        let store = crate::store::MessageStore::open(db_path)?;
        store.ensure_thread_kv()?;
        Ok(Box::new(store))
    }
}

/// A dry run's read-only view of the history database. An older database without the
/// per-thread KV table is an empty checkpoint (nothing is migrated to add it); writes are
/// refused. Live runs read the store directly and stay strict.
pub struct ReadOnlyCheckpoint {
    store: crate::store::MessageStore,
    has_kv: bool,
}

impl ReadOnlyCheckpoint {
    /// Wrap a store opened read-only.
    ///
    /// # Errors
    /// Returns the SQLite error of the table lookup.
    pub fn new(store: crate::store::MessageStore) -> Result<Self> {
        let has_kv: bool = store.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'thread_data')",
            [],
            |row| row.get(0),
        )?;
        Ok(Self { store, has_kv })
    }
}

impl TgCheckpoint for ReadOnlyCheckpoint {
    fn read(&self, key: &str) -> Result<Option<String>> {
        if self.has_kv {
            TgCheckpoint::read(&self.store, key)
        } else {
            Ok(None)
        }
    }

    fn write(&mut self, _key: &str, _value: &str) -> Result<()> {
        anyhow::bail!("chạy thử không ghi tiến độ cầu Telegram")
    }
}

/// Forward one Zalo message to Telegram. Downloads attachments into the
/// buffer dir (quota-checked), uploads, records mapping. Returns TG msg id.
#[allow(clippy::too_many_arguments)]
/// Build outbound job(s) for one Zalo message (no network send here —
/// caller batches jobs and flushes once to preserve order + survive 429).
pub async fn forward_zalo_to_tg(
    store: &mut crate::store::MessageStore,
    data_dir: &std::path::Path,
    quota_bytes: u64,
    tg_target: &str,
    thread: &crate::chat::Thread,
    msg: &crate::chat::ChatMessage,
    media: bool,
) -> Result<Vec<TgJob>> {
    let (chat, topic) = split_tg_target(tg_target);
    let caption = format!("{} · {}", msg.sender, msg.time);
    // Attachment? PR1 is text-only: describe it, skip download.
    let url = msg.link_url.clone().filter(|u| !u.is_empty());
    if url.is_none() || !media {
        let mut text = if msg.text.trim().is_empty() { "(tin nhắn rỗng)".to_string() } else { msg.text.clone() };
        if url.is_some() && !media {
            text.push_str("\n[đính kèm: xem trên Zalo — media ở PR2]");
        }
        // Reply-chain: if this Zalo msg quotes another, map to its TG msg.
        // reply_to_* fields carry original sender/text; resolve via recent mappings is
        // best-effort here (full chain in PR3). Pass None for now.
        // echo-guard + reply-chain mapping filled in after flush (mid known then).
        return Ok(vec![TgJob::Text {
            chat,
            thread: topic,
            text: format!("{caption}\n{text}"),
            reply_to: None,
        }]);
    }
    let url = url.unwrap();
    // Download Zalo CDN → buffer (quota-checked).
    let dir = bridge_dir(data_dir, &thread.id);
    std::fs::create_dir_all(&dir)?;
    let fname = url
        .split(['?', '#'])
        .next()
        .unwrap_or("file.bin")
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("file.bin")
        .to_string();
    let dest = dir.join(format!("{}_{fname}", msg.id.replace('/', "_")));
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(120)).build()?;
    let bytes = client
        .get(&url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(bridge_http_error)?
        .bytes()
        .await
        .map_err(bridge_http_error)?
        .to_vec();
    ensure_quota(store, quota_bytes, bytes.len() as u64)?;
    if store.message_marked_deleted(&msg.id)? {
        crate::logger::log_sync("tg bridge: skipped a file of a deleted message");
        return Ok(Vec::new());
    }
    std::fs::write(&dest, &bytes)?;
    let is_photo = matches!(
        msg.kind,
        crate::message_model::MessageKind::Photo
    ) || dest
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))
        .unwrap_or(false);
    let label: String = if msg.text.trim().is_empty() { fname.clone() } else { msg.text.chars().take(120).collect() };
    let caption2 = format!("{caption}\n{label}");
    let registered = store.bridge_file_put(&BridgeFile {
        msg_id: format!("tgzalo-{}", msg.id),
        thread_id: thread.id.clone(),
        path: dest.to_string_lossy().to_string(),
        tg_file_id: String::new(),
        zalo_url: url,
        bytes: bytes.len() as u64,
        offset: bytes.len() as u64,
        done: true,
        last_access: crate::login::unix_now(),
    })?;
    if !registered {
        if let Err(e) = std::fs::remove_file(&dest) {
            if e.kind() != std::io::ErrorKind::NotFound {
                crate::logger::log_error("tg_bridge", "could not remove a file of a deleted message");
            }
        }
        return Ok(Vec::new());
    }
    Ok(vec![TgJob::File {
        chat,
        thread: topic,
        path: dest.to_string_lossy().to_string(),
        caption: caption2,
        is_photo,
    }])
}
