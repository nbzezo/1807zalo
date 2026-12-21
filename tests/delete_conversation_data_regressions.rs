//! T10b: deleting a conversation also cleans its related data, each table by its own policy;
//! a control conversation is untouched. SQLite `:memory:`, temp dirs for the bridge cache; no
//! network.

use std::path::{Path, PathBuf};
use zalo_rust::persist_queue::delete_and_clean;
use zalo_rust::saved_view::{view, SavedView};
use zalo_rust::scheduler::{count_cancellable_for_thread, init_scheduler_schema, targets_conversation};
use zalo_rust::store::{MessageStore, SavedItem, StoredMessage};
use zalo_rust::tg_bridge::{cache_dirs, remove_cache_files};
use zalo_rust::thread_delete::{confirm_text, success_toast, CONFIRM_TEXT};

const ACC: &str = "100200300";

fn store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn msg(id: &str, thread: &str) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: "s".into(),
        sender_name: "S".into(),
        text: format!("nội dung {id}"),
        msg_type: "webchat".into(),
        ts: 1,
        is_outgoing: false,
        raw_json: "{}".into(),
    }
}

fn n(db: &MessageStore, sql: &str) -> i64 {
    db.conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn exec(db: &MessageStore, sql: &str) {
    db.conn.execute_batch(sql).unwrap();
}

/// A conversation with a row in every related table.
fn seed(db: &mut MessageStore, tid: &str, bridge_path: &str) {
    db.upsert_message(&msg(&format!("{tid}-m1"), tid)).unwrap();
    exec(db, &format!(
        "INSERT INTO threads (thread_id, name) VALUES ('{tid}', 'Tên {tid}');
         INSERT INTO drafts (thread_id, text) VALUES ('{tid}', 'nháp');
         INSERT INTO message_reminders (thread_id, msg_id, due_at) VALUES ('{tid}', '{tid}-m1', 5);
         INSERT INTO message_reminders (thread_id, msg_id, due_at) VALUES ('', '{tid}-m1', 6);
         INSERT INTO message_edits (msg_id, thread_id, old_text, edited_at) VALUES ('{tid}-m1', '{tid}', 'cũ', 1);
         INSERT INTO message_edits (msg_id, thread_id, old_text, edited_at) VALUES ('{tid}-m1', '', 'cũ hơn', 2);
         INSERT INTO thread_vanish (thread_id, duration_sec, started_at_sec) VALUES ('{tid}', 60, 1);
         INSERT INTO thread_data (thread_id, key, value_json) VALUES ('{tid}', 'k', '1');
         INSERT INTO thread_script_logs (thread_id, name, msg) VALUES ('{tid}', 's', 'chạy');
         INSERT INTO thread_scripts (thread_id, name, code) VALUES ('{tid}', 's', 'x');
         INSERT INTO bridge_files (msg_id, thread_id, path) VALUES ('{tid}-b', '{tid}', '{bridge_path}');
         INSERT INTO group_notes (thread_id, note, updated_at) VALUES ('{tid}', 'ghi chú', 1);
         INSERT INTO backup_media (msg_id, data, extension) VALUES ('{tid}-m1', x'00', 'jpg');
         INSERT INTO backup_unknown_records (msg_id, payload) VALUES ('{tid}-m1', '{{}}');
         INSERT INTO saved_items (msg_id, thread_id, created_at) VALUES ('{tid}-m1', '{tid}', 1);
         INSERT INTO shared_label_links (account_id, target_kind, target_id, label_id) VALUES ('{ACC}', 'thread', '{tid}', 1);"
    ));
    db.add_group_watch(tid, "khẩn").unwrap();
    for status in ["pending", "failed", "sending", "sent"] {
        exec(db, &format!(
            "INSERT INTO scheduled_messages (thread_id, is_group, text, deliver_at, created_at, status)
             VALUES ('{tid}', 0, 'hẹn', 9, 1, '{status}')"
        ));
    }
}

fn prepared() -> MessageStore {
    let mut db = store();
    init_scheduler_schema(&db.conn).unwrap();
    zalo_rust::personal_notes::ensure_schema(&db.conn).unwrap();
    zalo_rust::personal_tasks::ensure_schema(&db.conn).unwrap();
    exec(&db, &format!(
        "INSERT INTO shared_labels (id, account_id, name, name_key, color, position) VALUES (1, '{ACC}', 'Việc', 'viec', 0, 0);
         INSERT INTO shared_labels (id, account_id, name, name_key, color, position) VALUES (2, '999', 'Khác', 'khac', 0, 0);
         INSERT INTO shared_label_links (account_id, target_kind, target_id, label_id) VALUES ('999', 'thread', 'T', 2);
         INSERT INTO shared_label_links (account_id, target_kind, target_id, label_id) VALUES ('{ACC}', 'folder', 'T', 1);
         INSERT INTO bridge_sent (tg_key, zalo_msg_id, ts) VALUES ('tg-1', 'T-m1', 1);
         INSERT INTO personal_notes (account_id, revision, title, body, checklist_json, color_json, pinned, archived,
             created_at_ms, updated_at_ms, source_json)
             VALUES ('{ACC}', 1, 'Ghi', 'từ T', '[]', 'null', 0, 0, 1, 1, '{{\"thread_id\":\"T\"}}');
         INSERT INTO personal_tasks (account_id, revision, created_at_ms, updated_at_ms, content_json)
             VALUES ('{ACC}', 1, 1, 1, '{{\"thread_id\":\"T\"}}');"
    ));
    seed(&mut db, "T", "bridge/T/a.jpg");
    seed(&mut db, "C", "bridge/C/a.jpg");
    db
}

fn rows(db: &MessageStore, table: &str, tid: &str) -> i64 {
    n(db, &format!("SELECT COUNT(*) FROM {table} WHERE thread_id = '{tid}'"))
}

/// Every table a conversation can have rows in, counted for `tid` (each one separately).
fn snapshot(db: &MessageStore, tid: &str) -> Vec<(&'static str, i64)> {
    let by_thread = [
        "messages", "threads", "drafts", "message_reminders", "message_edits", "thread_vanish", "thread_data",
        "thread_script_logs", "thread_scripts", "bridge_files", "group_notes", "group_watch", "saved_items",
        "scheduled_messages",
    ];
    let mut out: Vec<(&'static str, i64)> = by_thread.iter().map(|t| (*t, rows(db, t, tid))).collect();
    let m1 = format!("{tid}-m1");
    out.push(("legacy reminders", n(db, &format!("SELECT COUNT(*) FROM message_reminders WHERE thread_id = '' AND msg_id = '{m1}'"))));
    out.push(("legacy edits", n(db, &format!("SELECT COUNT(*) FROM message_edits WHERE thread_id = '' AND msg_id = '{m1}'"))));
    out.push(("backup_media", n(db, &format!("SELECT COUNT(*) FROM backup_media WHERE msg_id = '{m1}'"))));
    out.push(("backup_unknown_records", n(db, &format!("SELECT COUNT(*) FROM backup_unknown_records WHERE msg_id = '{m1}'"))));
    out.push(("label links", n(db, &format!("SELECT COUNT(*) FROM shared_label_links WHERE account_id = '{ACC}' AND target_kind = 'thread' AND target_id = '{tid}'"))));
    out
}

/// Rows a conversation delete must never touch.
fn kept(db: &MessageStore) -> Vec<i64> {
    vec![
        n(db, "SELECT COUNT(*) FROM shared_labels"),
        n(db, "SELECT COUNT(*) FROM shared_label_links WHERE account_id = '999'"),
        n(db, "SELECT COUNT(*) FROM shared_label_links WHERE target_kind = 'folder'"),
        n(db, "SELECT COUNT(*) FROM bridge_sent"),
        n(db, "SELECT COUNT(*) FROM personal_notes"),
        n(db, "SELECT COUNT(*) FROM personal_tasks"),
    ]
}

#[test]
fn every_related_table_follows_its_policy_and_the_control_is_intact() {
    let mut db = prepared();
    let before_c = snapshot(&db, "C");
    let before_kept = kept(&db);
    assert!(before_c.iter().all(|(_, n)| *n > 0), "fixture has a row everywhere: {before_c:?}");
    let report = db.delete_conversation_data(ACC, "T", false, || Ok(())).unwrap();
    assert_eq!(report.cancelled_scheduled, 2, "pending + failed cancelled");
    assert_eq!(report.bridge_paths, vec!["bridge/T/a.jpg".to_string()]);
    for table in [
        "messages", "threads", "drafts", "message_reminders", "message_edits", "thread_vanish", "thread_data",
        "thread_script_logs", "thread_scripts", "bridge_files", "group_notes", "group_watch",
    ] {
        assert_eq!(rows(&db, table, "T"), 0, "{table} of T deleted");
    }
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_reminders WHERE msg_id = 'T-m1'"), 0, "legacy reminder row deleted");
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_edits WHERE msg_id = 'T-m1'"), 0, "legacy edit row deleted");
    assert_eq!(n(&db, "SELECT COUNT(*) FROM backup_media WHERE msg_id = 'T-m1'"), 0, "backup media cascades");
    assert_eq!(n(&db, "SELECT COUNT(*) FROM backup_unknown_records WHERE msg_id = 'T-m1'"), 0, "backup records cascade");
    assert_eq!(n(&db, &format!("SELECT COUNT(*) FROM shared_label_links WHERE account_id = '{ACC}' AND target_kind = 'thread' AND target_id = 'T'")), 0, "label link removed");

    assert_eq!(rows(&db, "saved_items", "T"), 1, "saved item kept");
    let statuses: Vec<String> = {
        let mut st = db.conn.prepare("SELECT status FROM scheduled_messages WHERE thread_id = 'T' ORDER BY status").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(statuses, ["sent"], "a claimed message is deleted too (F-T10b-1); a sent row is history");
    assert_eq!(snapshot(&db, "C"), before_c, "control conversation intact, table by table");
    assert_eq!(kept(&db), before_kept, "labels, other accounts' and folder links, bridge_sent, notes, tasks kept");
}

#[test]
fn an_edit_or_reminder_owned_by_another_thread_is_kept() {
    let mut db = prepared();
    exec(&db, "INSERT INTO message_edits (msg_id, thread_id, old_text, edited_at) VALUES ('T-m1', 'C', 'của C', 9);
               INSERT INTO message_reminders (thread_id, msg_id, due_at) VALUES ('C', 'T-m1', 9);");
    db.delete_conversation_data(ACC, "T", false, || Ok(())).unwrap();
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_edits WHERE msg_id = 'T-m1' AND thread_id = 'C'"), 1);
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_reminders WHERE msg_id = 'T-m1' AND thread_id = 'C'"), 1);
    let empty = db.delete_conversation_data(ACC, "", false, || Ok(())).unwrap();
    assert_eq!(empty.cancelled_scheduled, 0);
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_reminders WHERE thread_id = ''"), 1, "an empty id deletes nothing");
}

#[test]
fn a_failed_step_before_commit_rolls_every_table_back() {
    let mut db = prepared();
    let before = snapshot(&db, "T");
    let before_kept = kept(&db);
    assert!(db.delete_conversation_data(ACC, "T", false, || anyhow::bail!("list not writable")).is_err());
    assert_eq!(snapshot(&db, "T"), before, "every table rolled back");
    assert_eq!(kept(&db), before_kept);
}

#[test]
fn a_database_without_the_optional_tables_still_deletes() {
    let mut db = store();
    db.upsert_message(&msg("T-m1", "T")).unwrap();
    exec(&db, "DROP TABLE bridge_files; DROP TABLE drafts; DROP TABLE thread_scripts;");
    let report = db.delete_conversation_data(ACC, "T", false, || Ok(())).unwrap();
    assert_eq!(report.cancelled_scheduled, 0, "no scheduled_messages table");
    assert!(report.bridge_paths.is_empty());
    assert_eq!(rows(&db, "messages", "T"), 0);
    assert_eq!(count_cancellable_for_thread(&db.conn, "T", false).unwrap(), 0);
}

#[test]
fn delete_thread_keeps_its_old_scope() {
    let mut db = prepared();
    db.delete_thread("T").unwrap();
    assert_eq!(rows(&db, "messages", "T"), 0);
    assert_eq!(rows(&db, "drafts", "T"), 1, "history clear / leave group keep drafts");
    assert_eq!(rows(&db, "thread_scripts", "T"), 1);
    assert_eq!(rows(&db, "scheduled_messages", "T"), 4);
}

#[test]
fn legacy_group_ids_of_scheduled_messages_are_matched_by_conversation_type() {
    for row in ["42", "g42", "G42", "group_42", "g_42", "group/42"] {
        assert!(targets_conversation(row, true, "42", true), "{row}");
    }
    assert!(!targets_conversation("42", false, "42", true), "a 1-1 chat with the same id is another conversation");
    assert!(!targets_conversation("42", true, "42", false));
    assert!(!targets_conversation("421", true, "42", true));

    let mut db = store();
    init_scheduler_schema(&db.conn).unwrap();
    for (tid, is_group) in [("G42", 1), ("group_42", 1), ("g42", 1), ("42", 0)] {
        exec(&db, &format!(
            "INSERT INTO scheduled_messages (thread_id, is_group, text, deliver_at, created_at) VALUES ('{tid}', {is_group}, 'x', 9, 1)"
        ));
    }
    assert_eq!(count_cancellable_for_thread(&db.conn, "42", true).unwrap(), 3);
    let report = db.delete_conversation_data(ACC, "42", true, || Ok(())).unwrap();
    assert_eq!(report.cancelled_scheduled, 3);
    assert_eq!(n(&db, "SELECT COUNT(*) FROM scheduled_messages WHERE is_group = 0 AND thread_id = '42'"), 1, "the 1-1 row survives");
}

#[test]
fn confirmation_and_success_texts() {
    assert_eq!(confirm_text(Some(0)), CONFIRM_TEXT);
    let three = confirm_text(Some(3));
    assert!(three.starts_with(CONFIRM_TEXT));
    assert!(three.ends_with("3 tin hẹn giờ gửi tới cuộc trò chuyện này sẽ bị huỷ."));
    assert!(confirm_text(None).ends_with("Tin hẹn giờ gửi tới cuộc trò chuyện này (nếu có) sẽ bị huỷ."));
    assert_eq!(success_toast("An", 0), "Đã xoá hội thoại \"An\"");
    assert_eq!(success_toast("An", 2), "Đã xoá hội thoại \"An\". Đã huỷ 2 tin hẹn giờ.");
}

#[test]
fn a_saved_item_whose_original_is_gone_says_so() {
    let mut db = prepared();
    db.delete_conversation_data(ACC, "T", false, || Ok(())).unwrap();
    let items = db.list_saved_items();
    let t = items.iter().find(|i| i.thread_id == "T").unwrap();
    let c = items.iter().find(|i| i.thread_id == "C").unwrap();
    assert!(t.original_deleted && !c.original_deleted);
    assert_eq!(view(t), SavedView { body: "Tin gốc đã bị xoá".into(), body_muted: true, can_jump: false });
    let normal = view(c);
    assert_eq!(normal.body, "nội dung C-m1");
    assert!(!normal.body_muted && normal.can_jump);
    let long = SavedItem { text: "a".repeat(200), ..Default::default() };
    assert_eq!(view(&long).body.chars().count(), 141, "140 chars + ellipsis, as before");
}

// ── bridge cache files ─────────────────────────────────────────────────

fn temp_root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("t10b_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bridge")).unwrap();
    dir
}

fn file(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"x").unwrap();
}

/// A directory junction (no admin needed on Windows) or a symlink elsewhere.
fn redirect(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

#[test]
fn only_registered_files_inside_the_thread_cache_are_removed() {
    let root = temp_root("inside");
    let own = root.join("bridge").join("T").join("a.jpg");
    let legacy = root.join("bridge").join("group_42").join("b.jpg");
    let other = root.join("bridge").join("C").join("c.jpg");
    let outside = root.join("secret.txt");
    for p in [&own, &legacy, &other, &outside] {
        file(p);
    }
    let paths = vec![
        own.to_string_lossy().to_string(),
        "bridge/T/../C/c.jpg".to_string(),
        other.to_string_lossy().to_string(),
        outside.to_string_lossy().to_string(),
        "bridge/T/../../secret.txt".to_string(),
    ];
    assert_eq!(remove_cache_files(&root, "T", false, &paths), 1);
    assert!(!own.exists() && other.exists() && outside.exists());
    assert!(!root.join("bridge").join("T").exists(), "the emptied thread dir goes too");
    // Legacy group dir names are accepted for the same group, relative paths too.
    assert!(cache_dirs(&root, "42", true).contains(&root.join("bridge").join("group_42")));
    assert_eq!(remove_cache_files(&root, "42", true, &["bridge/group_42/b.jpg".to_string()]), 1);
    assert!(!legacy.exists());
    let sentinel = root.join("bridge").join("group_42").join("x");
    file(&sentinel);
    assert_eq!(remove_cache_files(&root, "42", false, &["bridge/group_42/x".to_string()]), 0);
    assert!(sentinel.exists(), "a 1-1 chat never reaches a group's legacy dir");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn a_drive_or_stream_file_name_never_escapes_the_cache_dir() {
    let root = temp_root("drive");
    std::fs::create_dir_all(root.join("bridge").join("T")).unwrap();
    let keep = root.join("bridge").join("T").join("keep.txt");
    file(&keep);
    // "<drive>:x" joined onto a dir would become drive-relative; "a.jpg:s" names a stream.
    let cwd = std::env::current_dir().unwrap();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let cwd_file = cwd.join(format!("t10b_probe_{}_{nanos}.txt", std::process::id()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&cwd_file).unwrap();
    let drive = match cwd.components().next() {
        Some(std::path::Component::Prefix(p)) => match p.kind() {
            std::path::Prefix::Disk(d) | std::path::Prefix::VerbatimDisk(d) => char::from(d),
            _ => panic!("test needs a drive-letter working directory"),
        },
        _ => panic!("test needs a drive-letter working directory"),
    };
    let paths = vec![
        format!("bridge/T/{drive}:{}", cwd_file.file_name().unwrap().to_string_lossy()),
        "bridge/T/keep.txt:stream".to_string(),
    ];
    assert_eq!(remove_cache_files(&root, "T", false, &paths), 0);
    assert!(cwd_file.exists() && keep.exists());
    let _ = std::fs::remove_file(&cwd_file);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_linked_cache_file_is_refused_and_its_target_kept() {
    let root = temp_root("filelink");
    let target = root.join("secret.txt");
    file(&target);
    let dir = root.join("bridge").join("T");
    std::fs::create_dir_all(&dir).unwrap();
    let link = dir.join("a.jpg");
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, &link);
    #[cfg(not(windows))]
    let made = std::os::unix::fs::symlink(&target, &link);
    made.expect("test setup: file symlink (needs Windows developer mode)");
    assert_eq!(remove_cache_files(&root, "T", false, &[link.to_string_lossy().to_string()]), 0);
    assert!(target.exists() && std::fs::symlink_metadata(&link).is_ok(), "neither the link nor its target is removed");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_file_registered_under_the_canonical_data_dir_is_found_from_another_spelling() {
    let root = temp_root("alias");
    let canonical = std::fs::canonicalize(&root).unwrap();
    let registered = zalo_rust::tg_bridge::bridge_dir(&canonical, "T").join("a.jpg");
    file(&registered);
    // The writer's root spelled differently (here with a `..` hop) still matches.
    let alias = root.join("bridge").join("..");
    assert_eq!(remove_cache_files(&alias, "T", false, &[registered.to_string_lossy().to_string()]), 1);
    assert!(!registered.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn redirected_cache_directories_and_linked_files_are_refused() {
    let root = temp_root("redirect");
    let elsewhere = root.join("elsewhere");
    file(&elsewhere.join("a.jpg"));
    assert!(redirect(&root.join("bridge").join("T"), &elsewhere), "test setup: junction/symlink");
    let via_dir = root.join("bridge").join("T").join("a.jpg");
    assert_eq!(remove_cache_files(&root, "T", false, &[via_dir.to_string_lossy().to_string()]), 0);
    assert!(elsewhere.join("a.jpg").exists(), "a redirected thread dir is never followed");

    let root2 = temp_root("redirect_bridge");
    let outside = root2.join("outside");
    file(&outside.join("U").join("a.jpg"));
    std::fs::remove_dir(root2.join("bridge")).unwrap();
    assert!(redirect(&root2.join("bridge"), &outside));
    assert_eq!(remove_cache_files(&root2, "U", false, &["bridge/U/a.jpg".to_string()]), 0);
    assert!(outside.join("U").join("a.jpg").exists(), "a redirected bridge dir is never followed");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&root2);
}

#[test]
fn production_cleanup_removes_files_only_after_commit() {
    let root = temp_root("prod");
    let mut db = prepared();
    let t_file = root.join("bridge").join("T").join("a.jpg");
    let c_file = root.join("bridge").join("C").join("a.jpg");
    file(&t_file);
    file(&c_file);
    exec(&db, &format!(
        "UPDATE bridge_files SET path = '{}' WHERE thread_id = 'T';
         UPDATE bridge_files SET path = '{}' WHERE thread_id = 'C';",
        t_file.to_string_lossy(),
        c_file.to_string_lossy()
    ));
    // Registered paths that must never be removed: outside the cache, another thread's file.
    let outside = root.join("secret.txt");
    file(&outside);
    exec(&db, &format!(
        "INSERT INTO bridge_files (msg_id, thread_id, path) VALUES ('T-out', 'T', '{}');
         INSERT INTO bridge_files (msg_id, thread_id, path) VALUES ('T-other', 'T', '{}');",
        outside.to_string_lossy(),
        c_file.to_string_lossy()
    ));
    assert!(delete_and_clean(&mut db, &root, ACC, "T", false, || anyhow::bail!("no")).is_err());
    assert!(t_file.exists(), "a rolled back delete keeps the file");
    assert_eq!(rows(&db, "bridge_files", "T"), 3);
    let report = delete_and_clean(&mut db, &root, ACC, "T", false, || Ok(())).unwrap();
    assert_eq!(report.cancelled_scheduled, 2);
    assert_eq!(report.bridge_paths.len(), 3);
    assert!(!t_file.exists() && c_file.exists() && outside.exists());
    assert_eq!(rows(&db, "bridge_files", "T"), 0);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn a_cache_file_that_cannot_be_removed_leaves_the_delete_committed() {
    let root = temp_root("stuck");
    let mut db = prepared();
    let stuck = root.join("bridge").join("T").join("a.jpg");
    file(&stuck);
    exec(&db, &format!("UPDATE bridge_files SET path = '{}' WHERE thread_id = 'T';", stuck.to_string_lossy()));
    // Held open without delete sharing, so removing it fails.
    let holder = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(&stuck).unwrap()
    };
    let report = delete_and_clean(&mut db, &root, ACC, "T", false, || Ok(())).unwrap();
    assert_eq!(report.bridge_paths.len(), 1);
    assert_eq!(rows(&db, "messages", "T"), 0, "DB delete committed");
    assert!(stuck.exists(), "the file that could not be removed is still there");
    drop(holder);
    let _ = std::fs::remove_dir_all(&root);
}

// ── wiring (source scans) ──────────────────────────────────────────────

fn src(path: &str) -> String {
    std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let i = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let rest = &s[i..];
    let j = rest[start.len()..].find(end).map(|j| j + start.len()).unwrap_or(rest.len());
    &rest[..j]
}

#[test]
fn production_paths_use_the_conversation_policy() {
    let pq = src("src/persist_queue.rs");
    let delete = between(&pq, "pub fn delete(job: &DeleteJob", "\n}\n");
    assert!(delete.contains("crate::store_jobs::shared().flush("), "queued store jobs land first");
    let flush_at = delete.find("crate::store_jobs::shared().flush(").unwrap();
    let lock_at = delete.find("with_account_storage_lock").unwrap();
    assert!(flush_at < lock_at, "flushed before taking the storage lock");
    assert!(delete.contains("delete_and_clean_marked(&mut store, &root, uin, &job.thread_id, job.is_group, &job.held, || {"));
    assert!(delete.contains("write_thread_list(uin, &list)\n        })?;"), "the list is written inside the delete, before commit");
    let apply = between(&pq, "pub fn apply_to_store(", "\n}\n");
    assert!(apply.contains("delete_conversation_data_marked(&job.origin.uin, &job.thread_id, job.is_group"));
    let clean = between(&pq, "pub fn delete_and_clean_marked(", "\n}\n");
    let del_at = clean.find("store.delete_conversation_data_marked(").unwrap();
    let rm_at = clean.find("crate::tg_bridge::remove_account_cache_files(").unwrap();
    assert!(del_at < rm_at && clean[del_at..rm_at].contains("?;"), "files removed only after the commit succeeded");

    let gui = src("src/gui.rs");
    let ok = between(&gui, "crate::thread_delete::AfterLocal::DeleteOnServer(cancelled) => {", "crate::thread_delete::AfterLocal::RestoreAndReport(");
    for call in [
        "self.forget_deleted_thread_data(&pending.thread.id);",
        "crate::thread_delete::success_toast(&pending.name, cancelled)",
    ] {
        assert!(ok.contains(call), "{call}");
    }
    let forget = between(&gui, "fn forget_deleted_thread_data(", "\n    }\n");
    for call in [
        "self.refresh_scheduled_items();",
        "self.refresh_saved_items();",
        "self.refresh_draft_reminder_cache();",
        "self.acct.drafts.draft_map.remove(thread_id);",
        "self.acct.drafts.draft_reply_map.remove(thread_id);",
        "self.acct.profile.shared_labels.threads.remove(thread_id);",
        "self.acct.thread_data.thread_list_cache = None;",
        "self.acct.workspace.script_list_cache.remove(thread_id);",
        "self.acct.workspace.script_logs_cache.remove(thread_id);",
    ] {
        assert!(forget.contains(call), "{call}");
    }
    let editor = between(forget, "if self.acct.workspace.script_editor_thread == thread_id {", "\n        }");
    for call in ["self.acct.workspace.script_tab = 0;", "self.acct.workspace.script_editing_id = None;", "self.acct.workspace.script_code_draft.clear();", "self.acct.workspace.script_output.clear();"] {
        assert!(editor.contains(call), "only the deleted conversation's editor is closed: {call}");
    }
    let outside = forget.replace(editor, "");
    assert!(!outside.contains("script_code_draft"), "another conversation's unsaved script is kept");
    let picker = between(forget, "if self.acct.dialogs.remind_pick_msg.as_ref().is_some_and(|(tid, _, _)| tid == thread_id) {", "\n        }");
    assert!(picker.contains("self.acct.dialogs.remind_pick_msg = None;") && picker.contains("self.acct.dialogs.remind_custom_input.clear();"));
    for call in ["self.acct.workspace.group_note_drafts.remove(thread_id);", "self.acct.workspace.group_note_edited_at.remove(thread_id);", "self.acct.workspace.group_watch_cache.remove(thread_id);"] {
        assert!(forget.contains(call), "an unsaved group note cannot be flushed back: {call}");
    }
    let ws_src = src("src/gui/workspace.rs");
    let panel = between(&ws_src, "fn render_script_tab(", "let list_btn");
    assert!(
        panel.contains("self.bind_script_panel(&tid);") && gui.contains("let next = self.acct.workspace.script_panels.switch(&from, shown, thread_id);"),
        "another conversation's editor is never shown or run in this panel"
    );
    assert_eq!(ws_src.matches("self.acct.workspace.script_editor_thread = tid.clone();").count(), 2, "both ways of opening the editor record its conversation");
    assert!(gui.contains("self.show_toast(format!(\"⏰ Đã lưu tới hạn ({}): {}\", crate::scheduler::format_schedule_time(s.due_at), crate::saved_view::view(&s).body"));

    let bridge = src("src/tg_bridge.rs");
    let inner = between(&bridge, "async fn run_bridge_loop_inner(", "let token = std::env::var");
    assert!(inner.contains("let data_dir = std::fs::canonicalize(&data_dir).unwrap_or(data_dir);"), "cache paths registered under the canonical data dir");
    let ws = src("src/gui/workspace.rs");
    assert!(ws.contains("crate::thread_delete::confirm_text(del_scheduled)"));
    // P4d: the count is read on the store writer (`DeleteThreadConfirm`), still per conversation kind.
    let reads = src("src/store_reads.rs");
    assert!(reads.contains("crate::scheduler::count_cancellable_for_thread(&store.conn, &thread_id, is_group)"));
    assert!(between(&ws, "ThreadCtxAction::DeleteConv(tid, tname, is_group, last_msg_id) => {", "ThreadCtxAction::LeaveGroup").contains("StoreReadKind::DeleteThreadConfirm"));
    assert!(ws.contains("is_group: del_is_group,"));
    let modals = src("src/gui/modals.rs");
    assert!(modals.contains("let shown = crate::saved_view::view(&item);"));
    assert!(modals.contains("if shown.can_jump"));
}
