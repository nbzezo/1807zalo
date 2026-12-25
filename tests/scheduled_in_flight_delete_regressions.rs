//! F-T10b-1: a scheduled message already claimed (`sending`) for a conversation that is then
//! deleted must never be sent — neither later in the same batch nor after the batch is
//! released back to `pending`. SQLite `:memory:`; no network.

use zalo_rust::scheduler::{
    begin_send_on, claim_due_on, init_scheduler_schema, mark_scheduled_failed_on, release_claimed,
};
use zalo_rust::store::MessageStore;

const ACC: &str = "100200300";

fn prepared() -> MessageStore {
    let db = MessageStore::open(":memory:").unwrap();
    init_scheduler_schema(&db.conn).unwrap();
    db
}

fn schedule(db: &MessageStore, tid: &str, is_group: bool) -> i64 {
    db.conn
        .execute(
            "INSERT INTO scheduled_messages (thread_id, is_group, text, deliver_at, created_at)
             VALUES (?1, ?2, 'hẹn', 5, 1)",
            rusqlite::params![tid, i64::from(is_group)],
        )
        .unwrap();
    db.conn.last_insert_rowid()
}

fn status(db: &MessageStore, id: i64) -> Option<String> {
    db.conn
        .query_row("SELECT status FROM scheduled_messages WHERE id = ?1", [id], |r| r.get(0))
        .ok()
}

fn claimed_ids(db: &MessageStore) -> Vec<i64> {
    claim_due_on(&db.conn, 10).unwrap().into_iter().map(|m| m.id).collect()
}

#[test]
fn a_released_batch_never_resends_to_a_deleted_conversation() {
    let mut db = prepared();
    let t = schedule(&db, "T", false);
    let c = schedule(&db, "C", false);
    let batch = claimed_ids(&db);
    assert_eq!(batch, vec![t, c]);
    db.delete_conversation_data(ACC, "T", false, || Ok(())).unwrap();
    assert_eq!(status(&db, t), None, "the in-flight row of the deleted conversation is gone");
    // The batch stops (account switch) and goes back to pending.
    assert_eq!(release_claimed(&db.conn, &batch).unwrap(), 1, "only the control row goes back");
    assert_eq!(claimed_ids(&db), vec![c], "next tick only sends the control conversation");
}

#[test]
fn the_rest_of_a_running_batch_skips_a_deleted_conversation() {
    let mut db = prepared();
    let t = schedule(&db, "T", false);
    let c = schedule(&db, "C", false);
    assert_eq!(claimed_ids(&db), vec![t, c]);
    db.delete_conversation_data(ACC, "T", false, || Ok(())).unwrap();
    assert!(!begin_send_on(&db.conn, t).unwrap(), "deleted before its turn: not sent");
    assert!(begin_send_on(&db.conn, c).unwrap(), "control still sent");
}

#[test]
fn begin_send_only_accepts_a_claimed_row() {
    let db = prepared();
    let p = schedule(&db, "P", false);
    assert!(!begin_send_on(&db.conn, p).unwrap(), "a pending row was never claimed");
    assert!(!begin_send_on(&db.conn, 999).unwrap(), "a missing row");
}

#[test]
fn a_late_failure_does_not_bring_a_deleted_message_back() {
    let mut db = prepared();
    let t = schedule(&db, "T", false);
    assert_eq!(claimed_ids(&db), vec![t]);
    db.delete_conversation_data(ACC, "T", false, || Ok(())).unwrap();
    mark_scheduled_failed_on(&db.conn, t, "Mã lỗi Zalo 1").unwrap();
    assert_eq!(status(&db, t), None, "failure of a deleted message is not shown again");
    let left: i64 = db.conn.query_row("SELECT COUNT(*) FROM scheduled_messages", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_failure_of_a_live_message_is_still_recorded() {
    let db = prepared();
    let c = schedule(&db, "C", false);
    assert_eq!(claimed_ids(&db), vec![c]);
    mark_scheduled_failed_on(&db.conn, c, "Mã lỗi Zalo 1").unwrap();
    assert_eq!(status(&db, c).as_deref(), Some("failed"));
}

#[test]
fn a_late_failure_does_not_touch_a_row_released_to_pending() {
    let db = prepared();
    let c = schedule(&db, "C", false);
    let batch = claimed_ids(&db);
    release_claimed(&db.conn, &batch).unwrap();
    mark_scheduled_failed_on(&db.conn, c, "Mã lỗi Zalo 1").unwrap();
    assert_eq!(status(&db, c).as_deref(), Some("pending"), "only a claimed row is marked failed");
}

#[test]
fn in_flight_group_rows_match_in_canonical_form_but_not_a_1_1_chat() {
    let mut db = prepared();
    let legacy = schedule(&db, "g42", true);
    let one_to_one = schedule(&db, "42", false);
    claimed_ids(&db);
    let report = db.delete_conversation_data(ACC, "42", true, || Ok(())).unwrap();
    assert_eq!(report.cancelled_scheduled, 0, "in-flight rows are not counted as cancelled");
    assert_eq!(status(&db, legacy), None, "legacy group id matched");
    assert_eq!(status(&db, one_to_one).as_deref(), Some("sending"), "the 1-1 chat with the same number is kept");
}

#[test]
fn a_rolled_back_delete_keeps_the_in_flight_row() {
    let mut db = prepared();
    let t = schedule(&db, "T", false);
    claimed_ids(&db);
    assert!(db.delete_conversation_data(ACC, "T", false, || anyhow::bail!("no")).is_err());
    assert_eq!(status(&db, t).as_deref(), Some("sending"));
}

#[test]
fn a_database_without_the_scheduler_table_still_deletes() {
    let mut db = MessageStore::open(":memory:").unwrap();
    assert!(db.delete_conversation_data(ACC, "T", false, || Ok(())).is_ok());
}

// ── wiring (source scan) ──────────────────────────────────────────────

#[test]
fn the_scheduler_loop_checks_the_row_before_the_session_and_the_send() {
    let src = std::fs::read_to_string("src/app_core/worker.rs").unwrap().replace("\r\n", "\n");
    let start = src.find("for (index, item) in due.into_iter().enumerate()").expect("scheduler batch loop");
    let body = &src[start..];
    let begin = body.find("crate::scheduler::begin_send(").expect("begin_send in the batch loop");
    let checked = &body[begin..body.find("stale_origin(&s, &origin, \"scheduled send\")").expect("stale check")];
    assert!(checked.contains("Ok(false) => continue,"), "an unclaimed row is skipped");
    assert!(checked.contains("release_claimed_in(&db_path, &rest)") && checked.contains("unreleased.push("), "a failed check releases the rest");
    let stale = body.find("stale_origin(&s, &origin, \"scheduled send\")").expect("stale check");
    let send = body.find("send_group_message_with_client_id").expect("network send");
    assert!(begin < stale && stale < send, "row claim check, then session check, then send");
}
