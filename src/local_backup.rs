//! Password-encrypted backup of one account, and its restore on this or another machine.
//!
//! File layout: a 32-byte header (magic, PBKDF2 iterations, salt, zero padding) followed by
//! AES-256-GCM chunks of [`CHUNK_LEN`] plaintext bytes. The chunk nonce is the chunk counter plus
//! a "last chunk" flag and the header is the associated data, so a reordered, truncated or
//! extended file never decrypts. Every file has a fresh salt, hence a fresh key. The plaintext is
//! a zstd-compressed tar: `manifest.json`, `history.db`, `extras.json` (settings and contacts, see
//! [`crate::backup_extras`]), `notes/*` and optionally `media/<kind>/*`. Sign-in sessions, sync
//! keys, the app lock and anything tied to one machine are never included.
//!
//! A restore never touches the open database. [`restore`] verifies the whole file, merges the
//! messages already on this machine into the restored copy and leaves it in `restore_ready/`;
//! [`apply_pending_in`] swaps it in at the next start, before anything opens the database. The
//! replaced database and settings are kept in `before_restore/` until the next restore.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::backup_extras::Extras;

/// Extension of the backup file.
pub const FILE_EXTENSION: &str = "1807backup";
/// Shortest accepted backup password: the file is meant to sit on a cloud drive, where it can be
/// attacked offline.
pub const MIN_PASSWORD_CHARS: usize = 10;
/// PBKDF2-HMAC-SHA256 iterations of newly created files.
pub const KDF_ITERATIONS: u32 = 600_000;
/// Reminder text of scheduled messages that a restore parks instead of sending.
pub const PARKED_SCHEDULE_NOTE: &str = "Khôi phục từ bản sao lưu: hãy kiểm tra rồi hẹn giờ lại";

const MAGIC: &[u8; 8] = b"1807ZBK1";
const HEADER_LEN: usize = 32;
const SALT_LEN: usize = 16;
const CHUNK_LEN: usize = 1024 * 1024;
const TAG_LEN: usize = 16;
const KDF_RANGE: std::ops::RangeInclusive<u32> = 10_000..=10_000_000;
/// Version 2 added `extras.json`; older apps refuse it with a hint to update.
const FORMAT_VERSION: u32 = 2;
const MAX_MANIFEST_LEN: u64 = 64 * 1024;

const MANIFEST: &str = "manifest.json";
const DATABASE: &str = "history.db";
const EXTRAS: &str = "extras.json";
const NOTE_FILES_DIR: &str = "note_files";
const WORK_DIR: &str = "local_backup_work";
const READY_DIR: &str = "restore_ready";
const PREVIOUS_DIR: &str = "before_restore";
/// Encrypted file on its way to or from Google Drive.
const TRANSFER_DIR: &str = "drive_transfer";

const DAMAGED: &str = "Tệp sao lưu bị hỏng hoặc bị cắt ngắn";
pub(crate) const WRONG_PASSWORD: &str = "Sai mật khẩu hoặc tệp sao lưu bị hỏng";
pub(crate) const CANCELLED: &str = "Đã dừng tác vụ";

/// Steps of a restore as reported to its `progress`, in order. The download comes before.
pub const PHASE_CHECK: &str = "Đang giải mã và kiểm tra bản sao lưu…";
pub const PHASE_MESSAGES: &str = "Đang gộp tin nhắn hiện có…";
pub const PHASE_SETTINGS: &str = "Đang chuẩn bị cài đặt và danh bạ…";

static STARTUP_NOTICE: Mutex<Option<String>> = Mutex::new(None);

/// Where one account's data lives.
#[derive(Debug, Clone)]
pub struct AccountPaths {
    /// The `accounts/` folder.
    pub accounts_root: PathBuf,
    /// The account's own media folder (`<storage_root>/media/<uin>`).
    pub media_dir: PathBuf,
}

impl AccountPaths {
    /// Paths of `uin` in the running app.
    #[must_use]
    pub fn current(uin: &str) -> Self {
        Self {
            accounts_root: crate::account_manager::accounts_dir(),
            media_dir: crate::storage_manager::media_account_dir(uin),
        }
    }

    fn database(&self, uin: &str) -> PathBuf {
        self.accounts_root.join(format!("{uin}_history.db"))
    }

    fn account_dir(&self, uin: &str) -> PathBuf {
        self.accounts_root.join(uin)
    }
}

/// Choices of one backup run.
#[derive(Debug, Clone, Copy)]
pub struct BackupOptions {
    /// Include the photos, videos, files and recordings saved on this machine.
    pub include_media: bool,
    /// PBKDF2 iterations ([`KDF_ITERATIONS`] outside tests).
    pub iterations: u32,
}

/// Result of a finished backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSummary {
    pub path: PathBuf,
    pub bytes: u64,
    pub messages: u64,
}

/// Result of a restore that waits for the next start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreSummary {
    /// Unix seconds at which the backup was made.
    pub created_at: i64,
    /// Messages in the restored database, those already on this machine included.
    pub messages: u64,
    pub threads: u64,
    /// Messages whose file is on Drive and comes back when it is opened.
    pub drive_files: u64,
    /// Note attachments and media files added to this machine.
    pub files_added: usize,
    /// Scheduled messages parked instead of being sent.
    pub parked_schedules: usize,
    /// Auto-reply rules turned off until the user turns them on here.
    pub paused_rules: usize,
    /// Friends in the restored contact list.
    pub contacts: usize,
    /// Whether the backup held the app's settings; those of older apps do not.
    pub settings: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: u32,
    uin: String,
    created_at: i64,
    app_version: String,
    includes_media: bool,
}

/// Default file name of a backup made now. It carries no account id.
#[must_use]
pub fn default_file_name() -> String {
    format!(
        "1807zalo-{}.{FILE_EXTENSION}",
        chrono::Local::now().format("%Y%m%d-%H%M")
    )
}

/// Characters a new backup password still lacks, 0 when it is long enough.
#[must_use]
pub fn missing_password_chars(password: &str) -> usize {
    MIN_PASSWORD_CHARS.saturating_sub(password.chars().count())
}

/// Text of a failed run for the user: the plain reason when the file or password is at fault,
/// else the whole error chain.
#[must_use]
pub fn user_message(error: &anyhow::Error) -> String {
    let full = format!("{error:#}");
    [
        CANCELLED,
        WRONG_PASSWORD,
        DAMAGED,
        crate::drive_backup::RECONNECT,
        crate::drive_backup::DRIVE_FULL,
        crate::drive_sync::NO_CONNECTION,
        crate::drive_backup::API_DISABLED,
        crate::drive_backup::WRONG_CLIENT,
    ]
    .into_iter()
    .find(|reason| full.contains(reason))
    .map_or(full.clone(), str::to_owned)
}

struct ChunkCipher {
    cipher: Aes256Gcm,
    header: [u8; HEADER_LEN],
    counter: u32,
}

impl ChunkCipher {
    fn new(password: &str, header: [u8; HEADER_LEN]) -> Result<Self> {
        if &header[..8] != MAGIC {
            bail!("Đây không phải tệp sao lưu của 1807zalo");
        }
        let mut word = [0u8; 4];
        word.copy_from_slice(&header[8..12]);
        let iterations = u32::from_be_bytes(word);
        if !KDF_RANGE.contains(&iterations) {
            bail!(DAMAGED);
        }
        let key = Zeroizing::new(crate::app_lock::pbkdf2_hmac_sha256(
            password.as_bytes(),
            &header[12..12 + SALT_LEN],
            iterations,
        ));
        let cipher = Aes256Gcm::new_from_slice(key.as_ref())
            .map_err(|_| anyhow::anyhow!("Không khởi tạo được bộ mã hóa"))?;
        Ok(Self { cipher, header, counter: 0 })
    }

    fn next_nonce(&mut self, last: bool) -> io::Result<[u8; 12]> {
        let mut nonce = [0u8; 12];
        nonce[7..11].copy_from_slice(&self.counter.to_be_bytes());
        nonce[11] = u8::from(last);
        self.counter = self
            .counter
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Bản sao lưu quá lớn"))?;
        Ok(nonce)
    }

    fn seal(&mut self, plain: &[u8], last: bool) -> io::Result<Vec<u8>> {
        let nonce = self.next_nonce(last)?;
        self.cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: &self.header })
            .map_err(|_| io::Error::other("Không mã hóa được bản sao lưu"))
    }

    fn open(&mut self, sealed: &[u8], last: bool) -> io::Result<Vec<u8>> {
        let first = self.counter == 0;
        let nonce = self.next_nonce(last)?;
        self.cipher
            .decrypt(Nonce::from_slice(&nonce), Payload { msg: sealed, aad: &self.header })
            .map_err(|_| {
                io::Error::other(if first {
                    WRONG_PASSWORD
                } else {
                    DAMAGED
                })
            })
    }
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::SeqCst) {
        return Err(io::Error::other(CANCELLED));
    }
    Ok(())
}

pub(crate) struct SealWriter<'a, W: Write> {
    out: W,
    cipher: ChunkCipher,
    buffer: Vec<u8>,
    cancelled: &'a AtomicBool,
}

impl<'a, W: Write> SealWriter<'a, W> {
    pub(crate) fn create(mut out: W, password: &str, iterations: u32, cancelled: &'a AtomicBool) -> Result<Self> {
        let mut header = [0u8; HEADER_LEN];
        header[..8].copy_from_slice(MAGIC);
        header[8..12].copy_from_slice(&iterations.to_be_bytes());
        getrandom::fill(&mut header[12..12 + SALT_LEN])
            .map_err(|_| anyhow::anyhow!("Không tạo được số ngẫu nhiên"))?;
        let cipher = ChunkCipher::new(password, header)?;
        out.write_all(&header)?;
        Ok(Self { out, cipher, buffer: Vec::with_capacity(CHUNK_LEN), cancelled })
    }

    pub(crate) fn finish(mut self) -> io::Result<W> {
        let sealed = self.cipher.seal(&self.buffer, true)?;
        self.out.write_all(&sealed)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

impl<W: Write> Write for SealWriter<'_, W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        check_cancelled(self.cancelled)?;
        if self.buffer.len() == CHUNK_LEN {
            let sealed = self.cipher.seal(&self.buffer, false)?;
            self.out.write_all(&sealed)?;
            self.buffer.clear();
        }
        let take = data.len().min(CHUNK_LEN - self.buffer.len());
        self.buffer.extend_from_slice(&data[..take]);
        Ok(take)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) struct OpenReader<'a, R: Read> {
    input: R,
    cipher: ChunkCipher,
    /// Sealed chunk read ahead, needed to know whether the one before it is the last.
    ahead: Vec<u8>,
    plain: Vec<u8>,
    position: usize,
    finished: bool,
    cancelled: &'a AtomicBool,
}

fn read_sealed_chunk(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut chunk = Vec::new();
    input.take((CHUNK_LEN + TAG_LEN) as u64).read_to_end(&mut chunk)?;
    Ok(chunk)
}

impl<'a, R: Read> OpenReader<'a, R> {
    pub(crate) fn open(mut input: R, password: &str, cancelled: &'a AtomicBool) -> Result<Self> {
        let mut header = [0u8; HEADER_LEN];
        input
            .read_exact(&mut header)
            .map_err(|_| anyhow::anyhow!("Đây không phải tệp sao lưu của 1807zalo"))?;
        let cipher = ChunkCipher::new(password, header)?;
        let ahead = read_sealed_chunk(&mut input)?;
        Ok(Self { input, cipher, ahead, plain: Vec::new(), position: 0, finished: false, cancelled })
    }
}

impl<R: Read> Read for OpenReader<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.position == self.plain.len() {
            if self.finished || out.is_empty() {
                return Ok(0);
            }
            check_cancelled(self.cancelled)?;
            let next = if self.ahead.len() == CHUNK_LEN + TAG_LEN {
                read_sealed_chunk(&mut self.input)?
            } else {
                Vec::new()
            };
            let last = next.is_empty();
            self.plain = self.cipher.open(&self.ahead, last)?;
            self.position = 0;
            self.ahead = next;
            self.finished = last;
        }
        let take = out.len().min(self.plain.len() - self.position);
        out[..take].copy_from_slice(&self.plain[self.position..self.position + take]);
        self.position += take;
        Ok(take)
    }
}

/// Scratch folder of one run, inside the account's private folder and removed when dropped.
pub(crate) struct WorkDir(PathBuf);

impl WorkDir {
    fn create(account_dir: &Path) -> Result<Self> {
        Self::named(account_dir, WORK_DIR)
    }

    /// Scratch folder for a file on its way to or from Google Drive.
    pub(crate) fn transfer(paths: &AccountPaths, uin: &str) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(uin) {
            bail!("Thiếu mã tài khoản hiện tại");
        }
        Self::named(&paths.account_dir(uin), TRANSFER_DIR)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    fn named(account_dir: &Path, name: &str) -> Result<Self> {
        let dir = account_dir.join(name);
        remove_dir_if_exists(&dir)?;
        fs::create_dir_all(&dir).context("Không tạo được thư mục tạm")?;
        Ok(Self(dir))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn remove_dir_if_exists(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn remove_file_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn companion(db: &Path, suffix: &str) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn count_messages(db: &Path) -> Result<u64> {
    count(&Connection::open(db)?, "messages")
}

fn count(conn: &Connection, rows: &str) -> Result<u64> {
    let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {rows}"), [], |r| r.get(0))?;
    Ok(u64::try_from(count).unwrap_or(0))
}

pub(crate) fn new_archive_file(path: &Path) -> io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut out = BufWriter::new(new_archive_file(path)?);
    serde_json::to_writer(&mut out, value)?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(())
}

fn read_extras(path: &Path) -> Result<Option<Extras>> {
    match fs::read(path) {
        Ok(raw) => Ok(Some(serde_json::from_slice(&raw).context(DAMAGED)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn append_bytes<W: Write>(tar: &mut tar::Builder<W>, name: &str, content: &[u8]) -> Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_mode(0o600);
    header.set_size(content.len() as u64);
    tar.append_data(&mut header, name, content)?;
    Ok(())
}

fn append_file<W: Write>(tar: &mut tar::Builder<W>, name: &str, path: &Path) -> Result<()> {
    let file = File::open(path).with_context(|| format!("Không đọc được tệp {}", path.display()))?;
    let size = file.metadata()?.len();
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_mode(0o600);
    header.set_size(size);
    // A file that shrinks or grows while being read must not shift the entries after it.
    let exact = file.chain(io::repeat(0)).take(size);
    tar.append_data(&mut header, name, exact)?;
    Ok(())
}

/// Plain files directly inside `dir`, with names valid in an archive on every platform.
fn plain_files(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("Không đọc được thư mục {}", dir.display())),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str().filter(|n| is_safe_name(n)) {
            out.push((name.to_owned(), entry.path()));
        }
    }
    out.sort();
    Ok(out)
}

fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
}

fn is_media_kind(name: &str) -> bool {
    matches!(name, "photos" | "videos" | "files" | "voices" | "calls")
}

/// Write an encrypted backup of account `uin` to `target`, then read it back to verify it.
/// `target` is replaced only by a complete, verified file. Blocking.
///
/// # Errors
/// Returns a Vietnamese error when the data cannot be read, the file cannot be written or the run
/// was cancelled.
pub fn create(
    paths: &AccountPaths,
    uin: &str,
    target: &Path,
    password: &str,
    options: BackupOptions,
    cancelled: &AtomicBool,
    progress: &dyn Fn(&str),
) -> Result<BackupSummary> {
    if !crate::account_manager::is_safe_uin(uin) {
        bail!("Thiếu mã tài khoản hiện tại");
    }
    let live = paths.database(uin);
    if !live.is_file() {
        bail!("Tài khoản này chưa có dữ liệu trên máy để sao lưu");
    }
    let account_dir = paths.account_dir(uin);
    let work = WorkDir::create(&account_dir)?;
    progress("Đang chụp dữ liệu tin nhắn…");
    let snapshot = work.0.join(DATABASE);
    crate::store_migration::snapshot_database(&live, &snapshot)
        .context("Không chụp được dữ liệu tin nhắn")?;
    let messages = count_messages(&snapshot)?;
    let extras = Zeroizing::new(serde_json::to_vec(&Extras::collect(&paths.accounts_root, uin)?)?);

    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    remove_file_if_exists(&part)?;
    let file = new_archive_file(&part)
        .with_context(|| format!("Không ghi được vào {}", target.display()))?;
    let written = (|| -> Result<u64> {
        progress("Đang mã hóa bản sao lưu…");
        let sealed = SealWriter::create(BufWriter::new(file), password, options.iterations, cancelled)?;
        let mut tar = tar::Builder::new(zstd::stream::Encoder::new(sealed, 3)?);
        let manifest = serde_json::to_vec(&Manifest {
            format: FORMAT_VERSION,
            uin: uin.to_owned(),
            created_at: crate::login::unix_now(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            includes_media: options.include_media,
        })?;
        append_bytes(&mut tar, MANIFEST, &manifest)?;
        append_file(&mut tar, DATABASE, &snapshot)?;
        append_bytes(&mut tar, EXTRAS, &extras)?;
        for (name, path) in plain_files(&account_dir.join(NOTE_FILES_DIR))? {
            append_file(&mut tar, &format!("notes/{name}"), &path)?;
        }
        if options.include_media {
            progress("Đang thêm ảnh, video và tệp…");
            for kind in ["photos", "videos", "files", "voices", "calls"] {
                for (name, path) in plain_files(&paths.media_dir.join(kind))? {
                    append_file(&mut tar, &format!("media/{kind}/{name}"), &path)?;
                }
            }
        }
        let file = tar
            .into_inner()?
            .finish()?
            .finish()?
            .into_inner()
            .map_err(|e| e.into_error())?;
        file.sync_all()?;
        let bytes = file.metadata()?.len();
        progress("Đang kiểm tra lại bản sao lưu…");
        let sealed = OpenReader::open(BufReader::new(File::open(&part)?), password, cancelled)?;
        let mut plain = zstd::stream::Decoder::new(sealed)?;
        io::copy(&mut plain, &mut io::sink())?;
        fs::rename(&part, target)
            .with_context(|| format!("Không ghi được vào {}", target.display()))?;
        Ok(bytes)
    })();
    match written {
        Ok(bytes) => Ok(BackupSummary { path: target.to_path_buf(), bytes, messages }),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Unpack a decrypted archive into `dir`, checking every entry name and that the encrypted
/// stream ends where the archive does.
fn unpack(archive: impl Read, dir: &Path, uin: &str) -> Result<Manifest> {
    let mut plain = zstd::stream::Decoder::new(archive)?;
    let mut manifest: Option<Manifest> = None;
    let mut has_database = false;
    {
        let mut tar = tar::Archive::new(&mut plain);
        for entry in tar.entries()? {
            let mut entry = entry?;
            if entry.header().entry_type() != tar::EntryType::Regular {
                bail!(DAMAGED);
            }
            let name = std::str::from_utf8(&entry.path_bytes())
                .context(DAMAGED)?
                .to_owned();
            if manifest.is_none() {
                if name != MANIFEST {
                    bail!(DAMAGED);
                }
                let mut raw = Vec::new();
                (&mut entry).take(MAX_MANIFEST_LEN).read_to_end(&mut raw)?;
                let parsed: Manifest = serde_json::from_slice(&raw).context(DAMAGED)?;
                if !(1..=FORMAT_VERSION).contains(&parsed.format) {
                    bail!("Bản sao lưu được tạo bởi phiên bản mới hơn; hãy cập nhật ứng dụng");
                }
                if parsed.uin != uin {
                    bail!("Bản sao lưu thuộc tài khoản Zalo khác; hãy đăng nhập đúng tài khoản đó");
                }
                manifest = Some(parsed);
                continue;
            }
            let parts: Vec<&str> = name.split('/').collect();
            let target = match parts.as_slice() {
                [DATABASE] if !has_database => {
                    has_database = true;
                    dir.join(DATABASE)
                }
                [EXTRAS] => dir.join(EXTRAS),
                ["notes", file] if is_safe_name(file) => dir.join("notes").join(file),
                ["media", kind, file] if is_media_kind(kind) && is_safe_name(file) => {
                    dir.join("media").join(kind).join(file)
                }
                _ => bail!(DAMAGED),
            };
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = new_archive_file(&target)?;
            io::copy(&mut entry, &mut out)?;
        }
    }
    io::copy(&mut plain, &mut io::sink())?;
    let manifest = manifest.context(DAMAGED)?;
    if !has_database {
        bail!(DAMAGED);
    }
    Ok(manifest)
}

/// Check the restored database, upgrade it, add the messages `live` already holds and disarm
/// everything that would send by itself. Returns the parked scheduled messages.
fn prepare_database(staged: &Path, live: &Path, uin: &str, work: &Path) -> Result<usize> {
    let staged_str = staged.to_str().context("Đường dẫn thư mục dữ liệu không hợp lệ")?;
    {
        let conn = Connection::open(staged)?;
        let check: String = conn
            .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
            .context(DAMAGED)?;
        if check != "ok" {
            bail!(DAMAGED);
        }
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > crate::store_migration::SCHEMA_VERSION {
            bail!("Bản sao lưu được tạo bởi phiên bản mới hơn; hãy cập nhật ứng dụng");
        }
    }
    crate::store_migration::migrate_db_file(staged_str).context("Không nâng cấp được bản sao lưu")?;
    crate::store_migration::remove_backups_for(staged)?;
    if live.is_file() {
        merge_live(staged, live, work)?;
    }
    let conn = Connection::open(staged)?;
    let owner: Option<String> = rusqlite::OptionalExtension::optional(conn.query_row(
        "SELECT value FROM storage_meta WHERE key = 'owner_uin'",
        [],
        |r| r.get(0),
    ))?;
    if owner.is_some_and(|owner| owner != uin) {
        bail!("Bản sao lưu thuộc tài khoản Zalo khác; hãy đăng nhập đúng tài khoản đó");
    }
    disarm(&conn)
}

/// Add the messages and Drive files of the database in use to a staged one.
fn merge_live(staged: &Path, live: &Path, work: &Path) -> Result<()> {
    let staged_str = staged.to_str().context("Đường dẫn thư mục dữ liệu không hợp lệ")?;
    let current = work.join("current.db");
    remove_file_if_exists(&current)?;
    crate::store_migration::snapshot_database(live, &current)
        .context("Không đọc được dữ liệu hiện có trên máy")?;
    crate::store::import_history_from_path_with_scratch(&current, staged_str, work)?;
    crate::drive_store::merge_from(&Connection::open(staged)?, &current)?;
    remove_file_if_exists(&current)?;
    Ok(())
}

/// Stop everything in a staged database that would send by itself, and leave it as one file.
/// Returns the parked scheduled messages.
fn disarm(conn: &Connection) -> Result<usize> {
    conn.execute("DELETE FROM outbox", [])?;
    let parked = conn.execute(
        "UPDATE scheduled_messages SET status = 'failed', error_msg = ?1
         WHERE status IN ('pending', 'sending')",
        [PARKED_SCHEDULE_NOTE],
    )?;
    conn.query_row("PRAGMA journal_mode = DELETE", [], |r| r.get::<_, String>(0))?;
    Ok(parked)
}

/// Move the files of `from` into `to`, keeping any file already there. Returns the files added.
fn add_files(from: &Path, to: &Path) -> Result<usize> {
    let mut added = 0;
    for (name, source) in plain_files(from)? {
        fs::create_dir_all(to)?;
        let target = to.join(name);
        if fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        if fs::rename(&source, &target).is_err() {
            if let Err(e) = fs::copy(&source, &target) {
                let _ = fs::remove_file(&target);
                return Err(e).with_context(|| format!("Không ghi được tệp {}", target.display()));
            }
        }
        added += 1;
    }
    Ok(added)
}

/// Verify the backup `source` of account `uin` and stage it for the next start. The database in
/// use is only read. The staged folder is assembled aside and moved in as a whole. The key of the file
/// store never waits there: it goes straight into the sealed backup settings. Blocking.
///
/// # Errors
/// Returns a Vietnamese error for a wrong password, a damaged file, another account's backup, a
/// failed write or a cancelled run; nothing is staged then.
pub fn restore(
    paths: &AccountPaths,
    uin: &str,
    source: &Path,
    password: &str,
    cancelled: &AtomicBool,
    progress: &dyn Fn(&str),
) -> Result<RestoreSummary> {
    if !crate::account_manager::is_safe_uin(uin) {
        bail!("Thiếu mã tài khoản hiện tại");
    }
    let file = File::open(source).context("Không mở được tệp sao lưu")?;
    let account_dir = paths.account_dir(uin);
    let work = WorkDir::create(&account_dir)?;
    progress(PHASE_CHECK);
    let archive = OpenReader::open(BufReader::new(file), password, cancelled)?;
    let manifest = unpack(archive, &work.0, uin)?;
    progress(PHASE_MESSAGES);
    let staged = work.0.join(DATABASE);
    let parked_schedules = prepare_database(&staged, &paths.database(uin), uin, &work.0)?;
    let messages = count_messages(&staged)?;
    let (threads, drive_files) = {
        let conn = Connection::open(&staged)?;
        let used = "(SELECT DISTINCT thread_id FROM messages)";
        (count(&conn, used)?, count(&conn, "drive_items WHERE state = 1")?)
    };
    progress(PHASE_SETTINGS);
    let mut extras = read_extras(&work.0.join(EXTRAS))?.unwrap_or_default();
    let paused_rules = extras.pause_auto_reply(&paths.accounts_root, uin)?;
    check_cancelled(cancelled)?;

    if let Some(store) = extras.take_file_store() {
        crate::auto_backup::update(&paths.accounts_root, uin, |c| c.files.adopt(store))?;
    }
    let mut files_added = add_files(&work.0.join("notes"), &account_dir.join(NOTE_FILES_DIR))?;
    for kind in ["photos", "videos", "files", "voices", "calls"] {
        files_added += add_files(&work.0.join("media").join(kind), &paths.media_dir.join(kind))?;
    }
    let ready = account_dir.join(READY_DIR);
    let complete = work.0.join(READY_DIR);
    fs::create_dir_all(&complete)?;
    write_json(&complete.join(EXTRAS), &extras)?;
    fs::rename(&staged, complete.join(DATABASE)).context("Không chuẩn bị được dữ liệu khôi phục")?;
    remove_dir_if_exists(&ready)?;
    fs::rename(&complete, &ready).context("Không chuẩn bị được dữ liệu khôi phục")?;
    Ok(RestoreSummary {
        created_at: manifest.created_at,
        messages,
        threads,
        drive_files,
        files_added,
        parked_schedules,
        paused_rules,
        contacts: extras.contacts(),
        settings: extras.has_settings(),
    })
}

/// Whether `uin` has no history under `data_dir`, as on a new machine. A database from before the
/// per-account ones counts as history.
#[must_use]
pub fn is_new_here(data_dir: &Path, uin: &str) -> bool {
    crate::account_manager::is_safe_uin(uin)
        && !data_dir.join("accounts").join(format!("{uin}_history.db")).exists()
        && !data_dir.join("zalo_history.db").exists()
}

/// Whether a restore of `uin` waits for the next start.
#[must_use]
pub fn is_pending(paths: &AccountPaths, uin: &str) -> bool {
    paths.account_dir(uin).join(READY_DIR).join(DATABASE).is_file()
}

/// Drop a restore that waits for the next start.
///
/// # Errors
/// Returns the removal error.
pub fn discard_pending(paths: &AccountPaths, uin: &str) -> Result<()> {
    remove_dir_if_exists(&paths.account_dir(uin).join(READY_DIR))?;
    Ok(())
}

/// Delete every copy of the history this module keeps for `uin`, for a local data wipe.
///
/// # Errors
/// Returns the first removal error after trying every folder.
pub fn remove_copies(paths: &AccountPaths, uin: &str) -> Result<()> {
    let dir = paths.account_dir(uin);
    let mut first = Ok(());
    for name in [READY_DIR, PREVIOUS_DIR, WORK_DIR, TRANSFER_DIR] {
        let removed = remove_dir_if_exists(&dir.join(name));
        if first.is_ok() {
            first = removed;
        }
    }
    Ok(first?)
}

/// Swap the staged data of one account in. Every step leaves a state the next start can finish:
/// the settings go first, then the live database moves away in one rename and the staged one moves
/// in with another. Copies of the replaced settings are filed last, because the swap empties their
/// folder each time it is tried.
fn apply_account(accounts_root: &Path, uin: &str) -> Result<()> {
    let dir = accounts_root.join(uin);
    let staged = dir.join(READY_DIR);
    let ready = staged.join(DATABASE);
    let replaced = staged.join(PREVIOUS_DIR);
    if let Some(extras) = read_extras(&staged.join(EXTRAS))? {
        extras.apply(accounts_root, uin, &replaced)?;
        remove_file_if_exists(&staged.join(EXTRAS))?;
    }
    let live = accounts_root.join(format!("{uin}_history.db"));
    if live.is_file() {
        let previous = dir.join(PREVIOUS_DIR);
        let kept = previous.join(DATABASE);
        let busy = Connection::open(&live)
            .and_then(|c| c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0)));
        if matches!(busy, Ok(n) if n != 0) {
            bail!("dữ liệu đang được một tiến trình khác dùng");
        }
        // Messages kept arriving after the restore was prepared. A database that cannot be read
        // any more must not block the restore; it is still kept in `previous`.
        if let Err(e) = merge_live(&ready, &live, &staged) {
            crate::logger::log_error("local_backup::apply", &format!("newest messages not merged: {e:#}"));
        }
        disarm(&Connection::open(&ready)?)?;
        remove_dir_if_exists(&previous)?;
        fs::create_dir_all(&previous)?;
        if busy.is_err() {
            for suffix in ["-wal", "-shm"] {
                let _ = fs::copy(companion(&live, suffix), companion(&kept, suffix));
            }
        }
        fs::rename(&live, &kept)?;
    }
    for suffix in ["-wal", "-shm"] {
        remove_file_if_exists(&companion(&live, suffix))?;
    }
    fs::rename(&ready, &live)?;
    if let Err(e) = add_files(&replaced, &dir.join(PREVIOUS_DIR)) {
        crate::logger::log_error("local_backup::apply", &format!("old settings not kept: {e:#}"));
    }
    let _ = fs::remove_dir_all(staged);
    Ok(())
}

/// Finish every restore staged under `data_dir`. Call once at start, while holding the
/// single-instance lock and before any database is opened. A failed swap stays staged for the
/// next start. Returns the accounts restored.
pub fn apply_pending_in(data_dir: &Path) -> usize {
    let accounts_root = data_dir.join("accounts");
    let Ok(entries) = fs::read_dir(&accounts_root) else {
        return 0;
    };
    let mut applied = 0;
    let mut failure = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(uin) = name.to_str().filter(|n| crate::account_manager::is_safe_uin(n)) else {
            continue;
        };
        if !entry.path().join(READY_DIR).join(DATABASE).is_file() {
            continue;
        }
        match apply_account(&accounts_root, uin) {
            Ok(()) => applied += 1,
            Err(e) => {
                crate::logger::log_error("local_backup::apply_pending", &format!("{e:#}"));
                failure = Some(format!("Chưa khôi phục được bản sao lưu: {e:#}. Hãy mở lại ứng dụng để thử lại."));
            }
        }
    }
    let notice = failure.or_else(|| (applied > 0).then(|| "Đã khôi phục dữ liệu từ bản sao lưu.".to_owned()));
    if notice.is_some() {
        *STARTUP_NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = notice;
    }
    applied
}

/// Result line of [`apply_pending_in`] for the GUI, once.
pub fn take_startup_notice() -> Option<String> {
    STARTUP_NOTICE.lock().unwrap_or_else(|e| e.into_inner()).take()
}
