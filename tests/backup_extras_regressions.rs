//! Settings, contacts and rules carried by a backup (`backup_extras`). Temporary folders only.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde_json::{json, Value};
use zalo_rust::backup_extras::{ACCOUNT_KEYS, LOCAL_KEYS, PIN_KEYS, SHARED_KEYS};
use zalo_rust::local_backup::{
    apply_pending_in, create, is_new_here, is_pending, restore, AccountPaths, BackupOptions, RestoreSummary,
};
use zalo_rust::store::MessageStore;

const UIN: &str = "100200300";
const OTHER: &str = "999";
const PASSWORD: &str = "mật khẩu đủ dài";

struct Machine {
    root: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("accounts").join(UIN)).unwrap();
        MessageStore::open(root.path().join(format!("accounts/{UIN}_history.db")).to_str().unwrap()).unwrap();
        Self { root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn put(&self, name: &str, value: &Value) {
        std::fs::write(self.path(name), value.to_string()).unwrap();
    }

    fn get(&self, name: &str) -> Value {
        serde_json::from_slice(&std::fs::read(self.path(name)).unwrap()).unwrap()
    }

    fn paths(&self) -> AccountPaths {
        AccountPaths { accounts_root: self.path("accounts"), media_dir: self.path("media") }
    }

    fn backup(&self) -> PathBuf {
        let target = self.path("out.1807backup");
        let options = BackupOptions { include_media: false, iterations: 10_000 };
        create(&self.paths(), UIN, &target, PASSWORD, options, &AtomicBool::new(false), &|_| {}).unwrap();
        target
    }

    fn stage(&self, file: &Path) -> RestoreSummary {
        restore(&self.paths(), UIN, file, PASSWORD, &AtomicBool::new(false), &|_| {}).unwrap()
    }
}

fn rules_file() -> String {
    format!("accounts/{UIN}/autoreply_rules.json")
}

fn threads_file() -> String {
    format!("accounts/{UIN}_threads.json")
}

fn thread(id: &str, name: &str, friend: bool) -> Value {
    json!({"id": id, "name": name, "preview": "", "time": "", "avatar": null, "is_group": false,
        "messages": [], "presentation": {"is_friend": friend}, "unread": {"count": 7}})
}

/// The machine whose backup the tests carry over.
fn old_machine() -> Machine {
    let old = Machine::new();
    old.put("app_settings.json", &json!({
        "theme_mode": "light", "font_scale": 1.25, "quick_reply_items": ["Dạ vâng"],
        "hidden_chat_pin_enabled": true, "hidden_chat_pin_salt": "salt", "hidden_chat_pin_hash": "hash",
        "pinned_threads_by_uin": {UIN: ["t1"], OTHER: ["secret-other"]},
        "hidden_threads_by_uin": {UIN: ["h1"]},
        "own_names_by_uin": {UIN: {"t1": {"name": "Anh An", "from_zalo": "An"}}},
        "download_dir": "C:/old-machine", "proxy_url": "http://old-proxy", "llm_api_key": "old-key",
    }));
    old.put("theme.json", &json!({"primary": "#112233"}));
    old.put("custom_stickers.json", &json!([{"cate_id": 1, "name": "Mèo", "sticker_ids": [5]}]));
    old.put(&rules_file(), &json!([{"id": "busy", "keyword": "/busy", "reply_text": "Bận"}]));
    old.put(&threads_file(), &json!([thread("t1", "An", true), thread("t2", "Người lạ", false)]));
    old
}

#[test]
fn a_new_machine_gets_settings_contacts_stickers_and_theme() {
    let file = old_machine().backup_kept();
    let new = Machine::new();
    let done = new.stage(&file.1);
    assert_eq!((done.contacts, done.paused_rules, done.settings), (1, 1, true));
    assert!(!new.path("app_settings.json").exists(), "nothing changes before the restart");

    assert_eq!(apply_pending_in(new.root.path()), 1);
    assert!(!is_pending(&new.paths(), UIN) && !new.path(&format!("accounts/{UIN}/restore_ready")).exists());
    let settings = new.get("app_settings.json");
    assert_eq!(settings["theme_mode"], "light");
    assert_eq!(settings["font_scale"], 1.25);
    assert_eq!(settings["quick_reply_items"], json!(["Dạ vâng"]));
    assert_eq!(settings["pinned_threads_by_uin"], json!({UIN: ["t1"]}), "other accounts stay home");
    assert_eq!(settings["hidden_threads_by_uin"][UIN], json!(["h1"]));
    assert_eq!(settings["own_names_by_uin"][UIN]["t1"]["name"], "Anh An");
    assert_eq!(settings["hidden_chat_pin_hash"], "hash", "hidden conversations come with their PIN");
    for key in LOCAL_KEYS {
        assert!(settings.get(*key).is_none(), "{key} left its machine");
    }
    assert_eq!(new.get("theme.json"), json!({"primary": "#112233"}));
    assert_eq!(new.get("custom_stickers.json")[0]["name"], "Mèo");
    assert_eq!(new.get(&rules_file())[0]["enabled"], false, "two machines must not both answer");
    let threads = new.get(&threads_file());
    assert_eq!(threads.as_array().unwrap().len(), 2);
    assert_eq!(threads[1]["name"], "Người lạ");
    assert!(threads[0].get("unread").is_none());
    // The app can read what was written.
    zalo_rust::app_core::settings::switch_account_settings_json(&settings.to_string(), None, UIN, 0).unwrap();
    serde_json::from_value::<Vec<zalo_rust::chat::Thread>>(threads).unwrap();
}

#[test]
fn a_machine_in_use_keeps_its_own_pin_hidden_chats_accounts_and_files() {
    let file = old_machine().backup_kept();
    let new = Machine::new();
    new.put("app_settings.json", &json!({
        "theme_mode": "dark", "proxy_url": "http://mine",
        "hidden_chat_pin_enabled": true, "hidden_chat_pin_salt": "s2", "hidden_chat_pin_hash": "mine",
        "pinned_threads_by_uin": {UIN: ["x"], OTHER: ["keep"]},
        "hidden_threads_by_uin": {UIN: ["h2"]},
    }));
    new.put("custom_stickers.json", &json!([{"cate_id": 1, "name": "Của tôi", "sticker_ids": []}]));
    new.put(&rules_file(), &json!([
        {"id": "busy", "keyword": "cũ", "reply_text": "x", "enabled": true},
        {"id": "own", "keyword": "k", "reply_text": "y", "enabled": true},
    ]));
    new.put(&threads_file(), &json!([thread("t1", "Tên mới", true)]));
    assert_eq!(new.stage(&file.1).paused_rules, 0, "a rule already answering here goes on");
    assert_eq!(apply_pending_in(new.root.path()), 1);

    let settings = new.get("app_settings.json");
    assert_eq!(settings["theme_mode"], "light");
    assert_eq!(settings["proxy_url"], "http://mine");
    assert_eq!(settings["hidden_chat_pin_hash"], "mine");
    assert_eq!(settings["pinned_threads_by_uin"], json!({UIN: ["t1"], OTHER: ["keep"]}));
    assert_eq!(settings["hidden_threads_by_uin"][UIN], json!(["h1", "h2"]));
    assert_eq!(new.get("custom_stickers.json").as_array().unwrap().len(), 1);
    let rules = new.get(&rules_file());
    assert_eq!((&rules[0]["keyword"], &rules[1]["id"]), (&json!("/busy"), &json!("own")));
    let threads = new.get(&threads_file());
    assert_eq!((&threads[0]["name"], threads.as_array().unwrap().len()), (&json!("Tên mới"), 2));
    let kept = new.get(&format!("accounts/{UIN}/before_restore/app_settings.json"));
    assert_eq!(kept["theme_mode"], "dark", "the replaced settings are kept");
}

#[test]
fn a_restore_interrupted_after_the_settings_finishes_once() {
    let file = old_machine().backup_kept();
    let new = Machine::new();
    new.put("app_settings.json", &json!({"theme_mode": "dark"}));
    new.stage(&file.1);
    // The settings go in, then swapping the message database fails.
    let live = new.path(&format!("accounts/{UIN}_history.db"));
    std::fs::rename(&live, new.path("aside.db")).unwrap();
    std::fs::create_dir(&live).unwrap();
    assert_eq!(apply_pending_in(new.root.path()), 0);
    assert!(is_pending(&new.paths(), UIN));
    assert_eq!(new.get("app_settings.json")["theme_mode"], "light");
    std::fs::remove_dir(&live).unwrap();
    std::fs::rename(new.path("aside.db"), &live).unwrap();
    assert_eq!(apply_pending_in(new.root.path()), 1);
    assert!(new.path(&format!("accounts/{UIN}/before_restore/history.db")).is_file());
    assert_eq!(new.get("app_settings.json")["theme_mode"], "light");
    assert_eq!(new.get(&format!("accounts/{UIN}/before_restore/app_settings.json"))["theme_mode"], "dark");
}

#[test]
fn damaged_side_files_do_not_stop_a_backup_or_a_restore() {
    let old = Machine::new();
    for name in ["app_settings.json", "theme.json", "custom_stickers.json", &rules_file(), &threads_file()] {
        std::fs::write(old.path(name), "{cut").unwrap();
    }
    let done = old.stage(&old.backup());
    assert_eq!((done.contacts, done.settings), (0, false));
    assert_eq!(apply_pending_in(old.root.path()), 1);
    assert_eq!(std::fs::read_to_string(old.path("app_settings.json")).unwrap(), "{cut");
}

/// `tests/fixtures/backup_v1.1807backup` was written in the format of version 0.24.1.
#[test]
fn a_backup_without_settings_still_restores() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/backup_v1.1807backup");
    let new = Machine::new();
    new.put("app_settings.json", &json!({"theme_mode": "dark"}));
    let done = new.stage(&file);
    assert_eq!((done.messages, done.contacts, done.settings), (1, 0, false));
    assert_eq!(apply_pending_in(new.root.path()), 1);
    assert_eq!(new.get("app_settings.json")["theme_mode"], "dark");
}

#[test]
fn settings_from_before_the_account_maps_belong_to_the_only_account() {
    let old = Machine::new();
    old.put("app_settings.json", &json!({"pinned_threads": ["t1"], "hidden_threads": ["h1"]}));
    let file = old.backup();
    let new = Machine::new();
    new.stage(&file);
    apply_pending_in(new.root.path());
    assert_eq!(new.get("app_settings.json")["pinned_threads_by_uin"][UIN], json!(["t1"]));
}

/// A new setting must be put on one of the lists, or it would silently be missing after a restore.
#[test]
fn every_setting_is_either_carried_or_kept_local() {
    let all = zalo_rust::app_core::settings::switch_account_settings_json("{}", None, UIN, 0).unwrap();
    let all: serde_json::Map<String, Value> = serde_json::from_str(&all).unwrap();
    let mut listed: Vec<&str> = [SHARED_KEYS, PIN_KEYS, LOCAL_KEYS].concat();
    for (map, open) in ACCOUNT_KEYS {
        listed.extend([*map, *open].into_iter().filter(|key| !key.is_empty()));
    }
    listed.sort_unstable();
    let mut keys: Vec<&str> = all.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(listed, keys);
}

#[test]
fn a_setting_value_from_a_newer_app_falls_back_alone() {
    let raw = json!({"tray_bubble_mode": "FromTheFuture", "theme_style": "glass", "theme_mode": "light", "hidden_threads": ["h"]});
    let read = zalo_rust::app_core::settings::switch_account_settings_json(&raw.to_string(), None, UIN, 0).unwrap();
    let read: Value = serde_json::from_str(&read).unwrap();
    assert_eq!((&read["theme_mode"], &read["hidden_threads"]), (&json!("light"), &json!(["h"])));
    assert_eq!(read["theme_style"], "classic");
    assert!(zalo_rust::app_core::settings::switch_account_settings_json("{cut", None, UIN, 0).is_err());
}

#[test]
fn the_restore_offer_is_for_accounts_without_history_here() {
    let dir = tempfile::tempdir().unwrap();
    assert!(is_new_here(dir.path(), UIN));
    assert!(!is_new_here(dir.path(), "../x"));
    std::fs::write(dir.path().join("zalo_history.db"), "").unwrap();
    assert!(!is_new_here(dir.path(), UIN), "history from before the per-account files");
    assert!(!is_new_here(Machine::new().root.path(), UIN));

    let worker = include_str!("../src/app_core/worker.rs");
    let install = worker.find("async fn install_login(").unwrap();
    let asked = install + worker[install..].find("is_new_here(").unwrap();
    let active = install + worker[install..].find("set_active_uin(&uin)").unwrap();
    assert!(asked < active, "asked before the account's database is created");
}

impl Machine {
    /// The backup together with its machine, whose folder holds the file.
    fn backup_kept(self) -> (Self, PathBuf) {
        let file = self.backup();
        (self, file)
    }
}
