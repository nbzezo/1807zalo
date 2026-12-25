//! T1 part 2, point (b): media written for a request lands in the folder of the account that
//! made the request, never in the folder of whichever account is active when the write
//! happens (an image of account A finishing after a switch to B used to land in B's cache).
//! Media of an empty or unsafe owner uin is never written to disk (no shared fallback).

use std::path::PathBuf;
use std::sync::OnceLock;

use zalo_rust::account_manager::{
    ensure_media_cache_dir_for, ensure_owner_image_cache_path, owner_image_cache_path,
    owner_media_cache_dir, set_active_uin,
};
use zalo_rust::session::{LoginInfo, Session};
use zalo_rust::storage_manager::{
    cache_dir_for, cache_root, media_root, owner_media_category_dir, MediaCategory,
};

/// One storage root for the whole binary: the root is process-global and tests run in parallel.
fn root() -> &'static PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("zalo-media-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        zalo_rust::storage_manager::set_storage_root(&root.display().to_string());
        root
    })
}

fn src(path: &str) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .replace("\r\n", "\n")
}

/// `s` without any whitespace, so source checks do not depend on formatting.
fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let i = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let rest = &s[i..];
    let j = rest[start.len()..].find(end).unwrap_or_else(|| panic!("missing {end}")) + start.len();
    &rest[..j]
}

const UNSAFE_UINS: &[&str] = &["", "..", "../111111", "a/b", "a\\b", "a b", "C:", "111111\0"];

#[test]
fn an_empty_or_unsafe_owner_has_no_media_folder() {
    let root = root();
    let long = "1".repeat(65);
    for uin in UNSAFE_UINS.iter().copied().chain([long.as_str()]) {
        assert_eq!(owner_media_cache_dir(uin), None, "{uin:?}");
        assert_eq!(owner_media_category_dir(uin, MediaCategory::Photos), None, "{uin:?}");
        for key in ["thumb_abc", "hd_abc", "avt_abc", "stk_1_2"] {
            assert_eq!(owner_image_cache_path(uin, key), None, "{uin:?} {key}");
            assert_eq!(ensure_owner_image_cache_path(uin, key), None, "{uin:?} {key}");
        }
        assert_eq!(ensure_media_cache_dir_for(uin), None, "{uin:?}");
    }
    assert!(!cache_root().join("shared").exists(), "no shared cache fallback under {root:?}");
    assert!(!media_root().join("shared").exists(), "no shared media fallback under {root:?}");
}

#[test]
fn two_accounts_map_to_their_own_folders() {
    root();
    let a = owner_media_cache_dir("100001").expect("A");
    let b = owner_media_cache_dir("100002").expect("B");
    assert_ne!(a, b);
    assert_eq!(a, cache_dir_for("100001"));
    assert_eq!(b, cache_dir_for("100002"));

    assert_eq!(owner_image_cache_path("100001", "thumb_x"), Some(a.join("thumb_x.png")));
    assert_eq!(owner_image_cache_path("100002", "avt_x"), Some(b.join("avt_x.png")));
    let hd = owner_image_cache_path("100001", "hd_x").expect("hd");
    assert_eq!(hd, media_root().join("100001").join("photos").join("hd_x.png"));
    assert_eq!(
        owner_media_category_dir("100002", MediaCategory::Photos),
        Some(media_root().join("100002").join("photos"))
    );
}

#[test]
fn a_switch_between_capture_and_write_keeps_the_owner_folder() {
    root();
    set_active_uin("200001");
    let owner = String::from("200001");
    set_active_uin("200002");

    let thumb = ensure_owner_image_cache_path(&owner, "thumb_switch").expect("thumb");
    std::fs::write(&thumb, b"png").expect("write thumb");
    let hd = ensure_owner_image_cache_path(&owner, "hd_switch").expect("hd");
    std::fs::write(&hd, b"png").expect("write hd");
    let clip = ensure_media_cache_dir_for(&owner).expect("dir").join("clipboard_1_0.png");
    std::fs::write(&clip, b"png").expect("write clipboard");

    assert!(thumb.starts_with(cache_dir_for("200001")), "{thumb:?}");
    assert!(hd.starts_with(media_root().join("200001")), "{hd:?}");
    assert!(clip.starts_with(cache_dir_for("200001")), "{clip:?}");
    assert!(!cache_dir_for("200002").exists(), "B's cache stays untouched");
    assert!(!media_root().join("200002").exists(), "B's media stays untouched");

    set_active_uin("200001");
    assert_eq!(ensure_owner_image_cache_path(&owner, "thumb_switch"), Some(thumb), "A->B->A");
}

#[test]
fn a_session_names_the_owner_of_its_media() {
    root();
    let mut s = Session::new(false, false, false).expect("session");
    assert_eq!(zalo_rust::chat::media_owner_uin(&s), "");
    assert_eq!(ensure_media_cache_dir_for(zalo_rust::chat::media_owner_uin(&s)), None);
    s.login = Some(LoginInfo { uin: "300001".into(), ..Default::default() });
    set_active_uin("300002");
    assert_eq!(zalo_rust::chat::media_owner_uin(&s), "300001");
}

#[test]
fn worker_and_chat_writes_use_the_request_owner() {
    let chat = src("src/chat.rs");
    assert!(!chat.contains("ensure_media_cache_dir()"), "chat.rs resolves media from the session");
    let send = between(&chat, "pub async fn send_attachment_in_layout(", "\n}\n");
    assert!(send.contains("ensure_media_cache_dir_for(media_owner_uin(s))"), "{send}");

    let w = src("src/app_core/worker.rs");
    assert!(!w.contains("ensure_media_cache_dir()"), "the worker never asks for the active account's cache");
    assert!(!w.contains("ensure_media_category_dir("), "nor for a media folder with a shared fallback");
    for variant in ["FetchStickerImage {", "FetchVideoThumbnail {"] {
        let def = between(&w, &format!("    {variant}\n"), "    },");
        assert!(def.contains("scope: std::sync::Arc<BackupMediaScope>"), "{def}");
    }
    let sticker = squash(between(&w, "WorkerCmd::FetchStickerImage { scope, key, url } => {", "let (bytes_opt"));
    assert!(sticker.contains("ensure_owner_image_cache_path(&scope.account_id,&key"), "{sticker}");
    let video = squash(between(&w, "WorkerCmd::FetchVideoThumbnail { scope, key, url } => {", ".join(format!(\"{key}.png\"))"));
    assert!(video.contains("ensure_media_cache_dir_for(&scope.account_id)"), "{video}");
    let ami = squash(between(&w, "WorkerCmd::SendSticker {", "ami_fat_cat_{idx:02}.gif"));
    assert!(ami.contains("ensure_media_cache_dir_for(&origin.uin)"), "{ami}");
    let preload = squash(between(&w, "pub(crate) fn preload_disk_sticker_thumbnails(", "let mut missing"));
    assert!(preload.contains("owner_uin:&str") && preload.contains("ensure_media_cache_dir_for(owner_uin)else"), "{preload}");
}

#[test]
fn clipboard_screenshot_and_legacy_avatar_use_the_owner_folder() {
    let m = src("src/app_core/desktop.rs");
    assert!(!m.contains("ensure_media_cache_dir()"), "clipboard PNGs never follow the active account");
    let fin = squash(between(&m, "pub(crate) fn finalize_clipboard_rgba_image(", "write_new_png"));
    assert!(fin.contains("owner_uin:&str") && fin.contains("ensure_media_cache_dir_for(owner_uin)?"), "{fin}");
    let m = squash(&m);
    assert!(!m.contains("finalize_clipboard_rgba_image(dyn_img") && !m.contains("and_then(finalize_clipboard_rgba_image)"));

    let w = src("src/app_core/worker.rs");
    assert!(squash(&w).contains("read_clipboard_image_to_png(&account)"), "note paste uses the note's account");
    let shot = squash(between(&w, "pub(crate) fn capture_screen_interactive(", "ScreenshotCaptured"));
    assert!(shot.contains("finalize_clipboard_rgba_image(&origin.uin,"), "{shot}");
    assert!(squash(&src("src/gui.rs")).contains("read_clipboard_image_to_png(&self.user_uin)"));

    let t = src("src/app_core/textures.rs");
    for s in [&t, &src("src/gui/theme.rs")] {
        assert!(!s.contains("account_manager::media_cache_dir()"), "legacy avatar probe follows the scope");
    }
    assert!(squash(&t).contains("owner_media_cache_dir(&scope.account_id)"));
}

#[test]
fn every_gui_fetch_carries_the_gui_media_scope() {
    for path in [
        "src/app_core/textures.rs",
        "src/gui.rs",
        "src/gui/modals.rs",
        "src/gui/theme.rs",
        "src/gui/messages.rs",
    ] {
        let s = src(path);
        for variant in ["WorkerCmd::FetchStickerImage {", "WorkerCmd::FetchVideoThumbnail {"] {
            for (i, _) in s.match_indices(variant) {
                let body = &s[i..i + s[i..].find('}').expect("end")];
                assert!(body.contains("scope"), "{path}: {body}");
            }
        }
    }
}
