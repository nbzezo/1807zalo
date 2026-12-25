//! A1 (F-T10a-1, F-T10b-2, F-T10b-4): delete marks keep deleted data from coming back.
//! A deleted message never returns to storage; a deleted conversation reappears only when
//! storage has a message for it; the RAM filter agrees with the SQLite triggers.
//! SQLite `:memory:`; no network.

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::store::{MessageStore, StoredMessage};
use zalo_rust::tombstone::{norm_ts, HeldMessages, MessageKey, Tombstones, CUT_MARGIN_MS};

const ACC: &str = "100200300";
/// A fixed "now" well after every test timestamp, in milliseconds.
const T0: i64 = 1_760_000_000_000;

fn store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn msg(id: &str, thread: &str, ts: i64, outgoing: bool) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: "s".into(),
        sender_name: "S".into(),
        text: format!("nội dung {id}"),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: outgoing,
        raw_json: "{}".into(),
    }
}

fn with_cli(mut m: StoredMessage, cli: &str) -> StoredMessage {
    m.raw_json = format!("{{\"cliMsgId\":\"{cli}\"}}");
    m
}

fn n(db: &MessageStore, sql: &str) -> i64 {
    db.conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn has(db: &MessageStore, id: &str) -> bool {
    n(db, &format!("SELECT COUNT(*) FROM messages WHERE msg_id = '{id}'")) == 1
}

fn clear(db: &mut MessageStore, tid: &str) -> zalo_rust::tombstone::TombstoneRecord {
    db.delete_thread_marked(tid, false, false, &HeldMessages::default()).unwrap()
}

fn delete_conv(db: &mut MessageStore, tid: &str) -> zalo_rust::tombstone::TombstoneRecord {
    db.delete_conversation_data(ACC, tid, false, || Ok(())).unwrap().tombstone
}

#[test]
fn deleted_message_is_never_inserted_again_by_id() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 5_000, false)).unwrap();
    clear(&mut db, "T");
    assert!(!has(&db, "m1"));
    assert!(!db.upsert_message(&msg("m1", "T", T0 + 999_999, false)).unwrap(), "id mark wins over time");
    assert!(!has(&db, "m1"));
    db.conn
        .execute_batch("INSERT OR REPLACE INTO messages (msg_id, thread_id, ts) VALUES ('m1', 'T', 1)")
        .unwrap();
    assert!(!has(&db, "m1"), "REPLACE is blocked too");
    assert_eq!(n(&db, "SELECT COUNT(*) FROM messages_fts WHERE rowid NOT IN (SELECT rowid FROM messages)"), 0);
}

#[test]
fn outgoing_message_is_blocked_under_its_other_ids() {
    let mut db = store();
    db.upsert_message(&with_cli(msg("9001", "T", T0 - 5_000, true), "1712345678901")).unwrap();
    clear(&mut db, "T");
    for (id, cli) in [("out_1712345678901", ""), ("1712345678901", ""), ("glb-777", "1712345678901")] {
        let m = if cli.is_empty() { msg(id, "T", T0 + 50_000_000, true) } else { with_cli(msg(id, "T", T0 + 50_000_000, true), cli) };
        assert!(!db.upsert_message(&m).unwrap(), "{id} comes back");
    }
    assert!(db.upsert_message(&msg("9002", "T", T0 - 10_000_000, true)).unwrap(), "a new outgoing message is never blocked by time");
}

#[test]
fn cut_blocks_old_incoming_in_seconds_or_ms_and_admits_newer() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 60_000, false)).unwrap();
    let rec = clear(&mut db, "T");
    assert_eq!(rec.cut_ts, Some(T0 - 60_000));
    assert!(!rec.hide_empty);
    assert!(!db.upsert_message(&msg("old-ms", "T", T0 - 70_000, false)).unwrap());
    assert!(!db.upsert_message(&msg("old-s", "T", (T0 - 70_000) / 1000, false)).unwrap(), "seconds are normalised");
    assert!(db.upsert_message(&msg("new-s", "T", (T0 + 10_000) / 1000, false)).unwrap());
    assert!(db.upsert_message(&msg("new-ms", "T", T0 + 10_000, false)).unwrap());
    assert!(db.upsert_message(&msg("undated", "T", 0, false)).unwrap(), "no usable time: id rule only");
}

#[test]
fn cut_is_clamped_to_delete_time_plus_margin() {
    let mut db = store();
    let far_future = 4_000_000_000_000;
    db.upsert_message(&msg("m1", "T", far_future, false)).unwrap();
    let rec = clear(&mut db, "T");
    let cut = rec.cut_ts.unwrap();
    assert!(cut < far_future && cut <= T0 * 2, "a sender clock ahead does not push the cut");
    assert!(cut - CUT_MARGIN_MS <= std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
}

#[test]
fn cut_uses_thread_last_ts_and_held_messages_when_history_is_partial() {
    let mut db = store();
    db.conn
        .execute_batch(&format!("INSERT INTO threads (thread_id, name, last_ts) VALUES ('T', 'T', {})", T0 - 1_000))
        .unwrap();
    let held = HeldMessages {
        keys: vec![MessageKey::new("ram-only", "")],
        max_ts: T0 - 500,
    };
    let rec = db.delete_thread_marked("T", false, false, &held).unwrap();
    assert_eq!(rec.cut_ts, Some(T0 - 500));
    assert!(!db.upsert_message(&msg("ram-only", "T", T0 + 1, false)).unwrap(), "held ids are marked");
    assert!(!db.upsert_message(&msg("phone-sync", "T", T0 - 2_000, false)).unwrap());
}

#[test]
fn repeated_delete_keeps_the_larger_cut_and_hide_flag() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    delete_conv(&mut db, "T");
    db.upsert_message(&msg("m0", "T", T0 - 500, false)).unwrap();
    let rec = clear(&mut db, "T");
    assert_eq!(rec.cut_ts, Some(T0 - 500));
    assert!(rec.hide_empty, "a later history clear does not unhide a deleted conversation");
}

#[test]
fn history_clear_keeps_the_conversation_listed_and_drafts_work() {
    let mut db = store();
    db.conn.execute_batch("INSERT INTO threads (thread_id, name, last_ts) VALUES ('T', 'T', 1)").unwrap();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    clear(&mut db, "T");
    db.conn.execute_batch("INSERT INTO threads (thread_id, name, last_ts) VALUES ('T', 'T', 2)").unwrap();
    assert!(db.closed_thread_ids().unwrap().is_empty());
    assert!(db.all_threads().unwrap().iter().any(|t| t.thread_id == "T"));
    db.conn.execute_batch("INSERT INTO drafts (thread_id, text) VALUES ('T', 'nháp')").unwrap();
    assert_eq!(n(&db, "SELECT COUNT(*) FROM drafts"), 1);
}

#[test]
fn deleted_conversation_stays_hidden_until_a_new_message_arrives() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    delete_conv(&mut db, "T");
    db.conn.execute_batch("INSERT INTO threads (thread_id, name, last_ts) VALUES ('T', 'Tên cũ', 1)").unwrap();
    assert!(db.is_closed_thread("T").unwrap());
    assert!(!db.all_threads().unwrap().iter().any(|t| t.thread_id == "T"), "late metadata stays hidden");
    assert!(!db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap());
    assert!(db.is_closed_thread("T").unwrap(), "an old message does not reopen it");
    assert!(db.upsert_message(&msg("m2", "T", T0 + 5_000, false)).unwrap());
    assert!(!db.is_closed_thread("T").unwrap());
    let listed = db.all_threads().unwrap();
    assert!(listed.iter().any(|t| t.thread_id == "T" && t.name == "Tên cũ"), "reopens with its metadata");
    assert!(!db.upsert_message(&msg("m1", "T", T0 + 9_000, false)).unwrap(), "old message still blocked after reopen");
}

#[test]
fn cut_follows_the_canonical_group_id() {
    let mut db = store();
    db.upsert_message(&msg("m1", "g123", T0 - 1_000, false)).unwrap();
    let rec = db.delete_thread_marked("g123", true, true, &HeldMessages::default()).unwrap();
    assert!(rec.thread_ids.len() >= 2, "raw and canonical ids: {:?}", rec.thread_ids);
    for id in &rec.thread_ids {
        assert!(!db.upsert_message(&msg(&format!("x-{id}"), id, T0 - 2_000, false)).unwrap(), "{id}");
    }
}

#[test]
fn late_edit_of_a_deleted_message_is_dropped_but_new_ones_kept() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    db.save_message_edit("m1", "T", "bản cũ", 1).unwrap();
    clear(&mut db, "T");
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_edits"), 0, "a history clear removes the edit history");
    db.save_message_edit("m1", "T", "đến muộn", 2).unwrap();
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_edits"), 0);
    db.save_message_edit("m-new", "T", "tin mới", 3).unwrap();
    assert_eq!(n(&db, "SELECT COUNT(*) FROM message_edits"), 1, "id rule only: an edit may land before its row");
}

fn bridge(msg_id: &str, thread: &str) -> zalo_rust::tg_bridge::BridgeFile {
    zalo_rust::tg_bridge::BridgeFile {
        msg_id: msg_id.into(),
        thread_id: thread.into(),
        path: format!("/tmp/none/{msg_id}"),
        ..Default::default()
    }
}

#[test]
fn late_bridge_file_of_a_deleted_message_is_refused() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    clear(&mut db, "T");
    assert!(!db.bridge_file_put(&bridge("tgzalo-m1", "T")).unwrap());
    assert!(db.bridge_file_put(&bridge("tgzalo-m2", "T")).unwrap(), "history clear: new bridge files still land");
    assert!(db.bridge_file_put(&bridge("tgzalo-m2", "T")).unwrap(), "upsert of an existing row reports true");
}

#[test]
fn closed_conversation_refuses_bridge_files_except_new_telegram_sends() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    delete_conv(&mut db, "T");
    assert!(!db.bridge_file_put(&bridge("tgzalo-m9", "T")).unwrap());
    assert!(db.bridge_file_put(&bridge("ztg-5-6", "T")).unwrap(), "a Telegram-to-Zalo send may reopen it");
}

#[test]
fn deleting_one_message_marks_it() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    db.upsert_message(&msg("m2", "T", T0 - 900, false)).unwrap();
    db.delete_message("T", "m1", 0).unwrap();
    assert!(!db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap());
    assert!(has(&db, "m2"));
    assert!(db.message_marked_deleted("m1").unwrap());
}

#[test]
fn backup_restore_lifts_the_marks_of_restored_conversations() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    db.upsert_message(&msg("k1", "K", T0 - 1_000, false)).unwrap();
    delete_conv(&mut db, "T");
    delete_conv(&mut db, "K");
    let tx = db.conn.unchecked_transaction().unwrap();
    MessageStore::lift_tombstones_on(&tx, &[("T".to_string(), false)], &[]).unwrap();
    tx.commit().unwrap();
    assert!(db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap(), "restored conversation accepts its messages");
    assert!(!db.upsert_message(&msg("k1", "K", T0 - 1_000, false)).unwrap(), "other conversations keep their marks");
}

#[test]
fn startup_snapshot_skips_closed_conversations() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 1_000, false)).unwrap();
    delete_conv(&mut db, "T");
    let snapshot = serde_json::json!([
        {"id": "T", "name": "Đã xoá", "preview": "", "time": "", "avatar": null, "is_group": false, "messages": []},
        {"id": "U", "name": "Còn", "preview": "", "time": "", "avatar": null, "is_group": false, "messages": []}
    ])
    .to_string();
    let listed = db.ingest_startup_snapshot(snapshot.as_bytes()).unwrap();
    let ids: Vec<_> = listed.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["U"]);
}

// ---- RAM filter agrees with SQLite ----

fn chat(id: &str, ts: i64, outgoing: bool) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        text: format!("nội dung {id}"),
        ts,
        is_outgoing: outgoing,
        ..Default::default()
    }
}

#[test]
fn ram_filter_matches_the_trigger_case_table() {
    let mut db = store();
    db.upsert_message(&msg("m1", "T", T0 - 60_000, false)).unwrap();
    db.upsert_message(&with_cli(msg("o1", "T", T0 - 50_000, true), "1712345678901")).unwrap();
    let rec = clear(&mut db, "T");
    let mut ram = Tombstones::default();
    ram.absorb(&rec);
    assert_eq!(ram, db.tombstones().unwrap(), "loaded marks equal absorbed marks");
    let cases: Vec<(StoredMessage, ChatMessage)> = vec![
        (msg("m1", "T", T0 + 1, false), chat("m1", T0 + 1, false)),
        (msg("a1", "T", T0 - 70_000, false), chat("a1", T0 - 70_000, false)),
        (msg("a2", "T", (T0 - 70_000) / 1000, false), chat("a2", (T0 - 70_000) / 1000, false)),
        (msg("a3", "T", T0 - 70_000, true), chat("a3", T0 - 70_000, true)),
        (msg("a4", "T", T0 + 70_000, false), chat("a4", T0 + 70_000, false)),
        (msg("a5", "T", 0, false), chat("a5", 0, false)),
        (msg("out_1712345678901", "T", T0 + 1, true), chat("out_1712345678901", T0 + 1, true)),
        (msg("1712345678901", "T", T0 + 1, true), chat("1712345678901", T0 + 1, true)),
        (msg("b1", "U", T0 - 70_000, false), chat("b1", T0 - 70_000, false)),
    ];
    for (stored, ram_msg) in cases {
        let thread = stored.thread_id.clone();
        let id = stored.msg_id.clone();
        let sql = db.upsert_message(&stored).unwrap();
        assert_eq!(ram.admits_message(&thread, &ram_msg), sql, "case {id}");
    }
}

#[test]
fn norm_ts_matches_clock_and_treats_zero_as_unknown() {
    assert_eq!(norm_ts(0), None);
    assert_eq!(norm_ts(-5), None);
    assert_eq!(norm_ts(1_700_000_000), Some(1_700_000_000_000));
    assert_eq!(norm_ts(1_700_000_000_123), Some(1_700_000_000_123));
}

fn thread(id: &str, messages: Vec<ChatMessage>) -> Thread {
    let mut t = Thread {
        id: id.into(),
        name: id.into(),
        messages,
        ..Default::default()
    };
    t.refresh_sidebar_presentation();
    t.preview = t.messages.last().map(|m| m.text.clone()).unwrap_or_default();
    t
}

#[test]
fn filter_batch_rebuilds_previews_keeps_live_messages_and_drops_closed_threads() {
    let mut db = store();
    db.upsert_message(&msg("t1", "T", T0 - 1_000, false)).unwrap();
    db.upsert_message(&msg("c1", "C", T0 - 1_000, false)).unwrap();
    let mut ram = Tombstones::default();
    ram.absorb(&clear(&mut db, "T"));
    ram.absorb(&delete_conv(&mut db, "C"));
    let mut batch = vec![
        thread("T", vec![chat("t0", T0 - 2_000, false), chat("t1", T0 - 1_000, false)]),
        thread("C", vec![chat("c1", T0 - 1_000, false)]),
        thread("L", vec![chat("l1", T0 - 1_000, false)]),
        thread("R", vec![chat("r1", T0 + 5_000, false)]),
    ];
    let dropped = ram.filter_batch(&mut batch, |_| false);
    assert_eq!(dropped, 3);
    let ids: Vec<_> = batch.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["T", "L", "R"], "the closed conversation without live messages is dropped");
    let t = &batch[0];
    assert!(t.messages.is_empty() && t.preview.is_empty() && t.presentation.last_message_ts == 0, "history-cleared preview is cleared");

    let mut again = vec![thread("C", vec![chat("c1", T0 - 1_000, false), chat("c2", T0 + 5_000, false)])];
    ram.filter_batch(&mut again, |_| false);
    assert_eq!(again.len(), 1, "a live message reopens the conversation");
    assert_eq!(again[0].messages.len(), 1);
    assert_eq!(again[0].preview, "nội dung c2");
    assert_eq!(again[0].presentation.last_message_id, "c2");

    let mut shown = vec![thread("C", vec![])];
    ram.filter_batch(&mut shown, |id| id == "C");
    assert_eq!(shown.len(), 1, "a conversation the GUI shows is never dropped");
}

#[test]
fn gui_wires_the_filter_into_every_batch_and_absorbs_results() {
    let gui = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gui.rs")).unwrap().replace("\r\n", "\n");
    let wrapper = gui.split("fn admit_batch(").nth(1).unwrap();
    assert!(wrapper[..400].contains("self.drop_deleted(batch);"), "every normalised batch is filtered first");
    let drain = gui.split("fn handle_events(").nth(1).unwrap();
    let place = |text: &str| drain.find(text).unwrap_or_else(|| panic!("missing {text}"));
    assert!(place("arrivals::admit(event,") < place("                self.admit_batch(batch);"));
    assert!(place("                self.admit_batch(batch);") < place("self.handle_gui_event(ctx, event, delivery)"));
    assert!(gui.contains("let mut threads = threads;\n                self.drop_deleted(&mut threads);"), "phone sync results are filtered");
    assert!(gui.contains("GuiEvent::LocalThreadCleared { origin: _, op_id, kind: _, result, tombstone } => {\n                self.absorb_tombstone(&tombstone);"));
    assert!(gui.contains("GuiEvent::LocalThreadDeleted { origin, op_id, result, tombstone } => {\n                self.absorb_tombstone(&tombstone);"));
    assert!(gui.contains("self.delete_marks.forget();"), "a backup restore reloads the marks");
}

#[test]
fn restore_lifts_id_marks_written_under_another_id_form() {
    let mut db = store();
    db.upsert_message(&msg("m1", "g123", T0 - 1_000, false)).unwrap();
    db.delete_conversation_data(ACC, "g123", true, || Ok(())).unwrap();
    assert!(!db.upsert_message(&msg("m1", "g123", T0 - 1_000, false)).unwrap());
    let tx = db.conn.unchecked_transaction().unwrap();
    MessageStore::lift_tombstones_on(&tx, &[("123".to_string(), true)], &[]).unwrap();
    tx.commit().unwrap();
    assert!(!db.message_marked_deleted("m1").unwrap(), "id marks follow the canonical id");
    assert!(db.upsert_message(&msg("m1", "g123", T0 - 1_000, false)).unwrap());
}

#[test]
fn client_id_lookups_use_the_partial_index() {
    let db = store();
    let plan: Vec<String> = {
        let mut stmt = db
            .conn
            .prepare("EXPLAIN QUERY PLAN SELECT 1 FROM deleted_messages WHERE cli_msg_id = ?1 AND cli_msg_id <> ''")
            .unwrap();
        stmt.query_map(["x"], |r| r.get::<_, String>(3)).unwrap().map(|r| r.unwrap()).collect()
    };
    assert!(plan.iter().any(|p| p.contains("idx_deleted_messages_cli")), "{plan:?}");
    let sql: String = db
        .conn
        .query_row("SELECT sql FROM sqlite_master WHERE name = 'messages_tombstone_bi_v1'", [], |r| r.get(0))
        .unwrap();
    assert!(!sql.contains("cli_msg_id = NEW.cli_msg_id)"), "every client-id arm states <> '' so the index applies");
}

#[test]
fn deletes_take_the_write_lock_first_and_gui_keeps_ram_marks_current() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let store_src = std::fs::read_to_string(root.join("src/store.rs")).unwrap().replace("\r\n", "\n");
    for f in ["fn delete_thread_marked_then(", "pub fn delete_message("] {
        let body = store_src.split(f).nth(1).unwrap();
        let body = &body[..body.find("\n    }\n").unwrap()];
        assert!(body.contains("TransactionBehavior::Immediate"), "{f} reads before it writes");
    }
    let gui = std::fs::read_to_string(root.join("src/gui.rs")).unwrap().replace("\r\n", "\n");
    let deleted = gui.split("GuiEvent::MessageDeleted {\n").nth(1).unwrap();
    assert!(deleted[..1500].contains("self.delete_marks.add_keys(&removed);"), "a single delete reaches the RAM filter");
    let wiped = gui.split("GuiEvent::LocalDataWiped => {").nth(1).unwrap();
    assert!(wiped[..200].contains("self.delete_marks.forget();"), "a wipe drops the RAM marks");
}
