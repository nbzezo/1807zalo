//! What decoders on background threads need to know about textures: their names and largest side.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use super::events::BackupMediaScope;
use super::worker::WorkerCmd;

thread_local! {
    /// Scope of the signed-in account, set on the frontend's own thread.
    static BACKUP_MEDIA_SCOPE: RefCell<Arc<BackupMediaScope>> =
        RefCell::new(Arc::new(BackupMediaScope {
            account_id: String::new(),
            generation: 0,
            retired: Default::default(),
        }));
}

/// Until the frontend reports its real limit, assume what every supported GPU can hold.
static MAX_SIDE: AtomicU32 = AtomicU32::new(2048);

/// Called by the frontend once it knows what its renderer supports.
pub fn set_max_texture_side(side: usize) {
    MAX_SIDE.store(u32::try_from(side).unwrap_or(u32::MAX), Ordering::Relaxed);
}

pub fn max_texture_side() -> u32 {
    MAX_SIDE.load(Ordering::Relaxed)
}

/// Canonical cache key for photo/link thumbnails so `.jxl` and `.jpg` variants share one texture and cache file.
pub fn thumb_cache_key(url: &str) -> String {
    let canonical = crate::store::jxl_to_jpg_url(url);
    media_texture_key("thumb_", &canonical)
}

/// Canonical cache key for full-resolution image viewer textures so `.jxl` and `.jpg` share one cache entry.
pub fn hd_cache_key(url: &str) -> String {
    let canonical = crate::store::jxl_to_jpg_url(url);
    media_texture_key("hd_", &canonical)
}

fn media_texture_key(prefix: &str, url: &str) -> String {
    let hash = crate::crypto::md5_hex(url);
    if url.starts_with("backup-media:") {
        BACKUP_MEDIA_SCOPE.with(|scope| format!("{prefix}backup_{}_{hash}", scope.borrow().generation))
    } else {
        format!("{prefix}{hash}")
    }
}

fn retire_backup_media_scope() {
    backup_media_scope()
        .retired
        .store(true, Ordering::SeqCst);
}

pub(crate) fn backup_media_scope() -> Arc<BackupMediaScope> {
    BACKUP_MEDIA_SCOPE.with(|scope| scope.borrow().clone())
}

pub(crate) fn set_backup_media_scope(account_id: &str) {
    retire_backup_media_scope();
    BACKUP_MEDIA_SCOPE.with(|scope| {
        let generation = scope.borrow().generation.wrapping_add(1);
        scope.replace(Arc::new(BackupMediaScope {
            account_id: account_id.to_owned(),
            generation,
            retired: Default::default(),
        }));
    });
}

/// Cache key of the avatar photo at `url`. The same picture often comes with other query strings
/// and hosts. The `avt_` prefix keeps the whole square; `ava_` files were cut to a circle (#131).
pub(crate) fn avatar_key(url: &str) -> String {
    format!("avt_{}", avatar_hash(url))
}

fn avatar_hash(url: &str) -> String {
    let file = crate::chat::avatar_file_key(Some(url));
    crate::crypto::md5_hex(&file.unwrap_or_else(|| url.split('?').next().unwrap_or(url).to_owned()))
}

/// Command that loads the avatar photo at `url`, from an older cached copy when only that exists.
pub(crate) fn fetch_avatar(url: &str) -> WorkerCmd {
    let scope = backup_media_scope();
    let hash = avatar_hash(url);
    let legacy = crate::account_manager::owner_media_cache_dir(&scope.account_id)
        .map(|dir| (dir.join(format!("ava_{hash}.png")), dir.join(format!("avt_{hash}.png"))))
        .filter(|(legacy, current)| !current.is_file() && legacy.is_file());
    let url = legacy.map_or_else(|| url.to_owned(), |(legacy, _)| format!("local://{}", legacy.display()));
    WorkerCmd::FetchStickerImage { scope, key: format!("avt_{hash}"), url }
}
