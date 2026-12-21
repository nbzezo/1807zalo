//! P2: the writer keeps a batch whose SQLite write failed and writes it with the next batch;
//! a batch of a superseded account turn is dropped, never written to the new account.
//!
//! `write_from` opens the account database by path, so this file uses a temporary data
//! directory (its own process: the working directory and the active account are global).

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::persist_queue::{write_from, PersistBatch, RetryQueue, SummaryCache};
use zalo_rust::store::MessageStore;

const UIN: &str = "123456789";

fn thread(id: &str, msgs: &[(&str, &str)]) -> Thread {
    Thread {
        id: id.into(),
        name: format!("Hội thoại {id}"),
        messages: msgs
            .iter()
            .enumerate()
            .map(|(i, (mid, text))| ChatMessage {
                id: (*mid).into(),
                sender: "5550001".into(),
                text: (*text).into(),
                edited: true,
                ts: 1_700_000_000_000 + i as i64,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

fn texts(uin: &str, thread_id: &str) -> Vec<(String, String)> {
    let store = MessageStore::open(&zalo_rust::store::db_path_for_account(uin)).unwrap();
    let mut rows: Vec<(String, String)> = store
        .messages_for(thread_id, 100)
        .unwrap()
        .into_iter()
        .map(|m| (m.msg_id, m.text))
        .collect();
    rows.sort();
    rows
}

fn fail_writes(uin: &str, on: bool) {
    let conn = rusqlite::Connection::open(zalo_rust::store::db_path_for_account(uin)).unwrap();
    let sql = if on {
        "CREATE TRIGGER p2_fail BEFORE UPDATE ON messages BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
    } else {
        "DROP TRIGGER p2_fail;"
    };
    conn.execute_batch(sql).unwrap();
}

#[test]
fn a_failed_write_is_kept_and_a_superseded_turn_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_current_dir(dir.path()).unwrap();
    zalo_rust::account_manager::set_active_uin(UIN);
    let epoch = zalo_rust::account_manager::account_epoch();
    let mut cache = SummaryCache::default();
    let mut retry = RetryQueue::default();
    let order = vec!["100".to_string(), "200".to_string()];

    let first = PersistBatch::full(
        UIN.into(),
        epoch,
        vec![thread("100", &[("1001", "a"), ("1002", "b")]), thread("200", &[("2001", "c")])],
    );
    let mut slot = Some(retry.merge(first, 0));
    write_from(&mut slot, &mut cache).unwrap();
    assert!(slot.is_none(), "a written batch is taken out");

    fail_writes(UIN, true);
    let edit = PersistBatch::changed(UIN.into(), epoch, vec![thread("100", &[("1001", "a sửa")])], order.clone());
    let mut slot = Some(retry.merge(edit, 0));
    assert!(write_from(&mut slot, &mut cache).is_err());
    let failed = slot.take().expect("an SQLite failure leaves the batch to keep");
    retry.keep(failed, 0);
    fail_writes(UIN, false);

    let next = PersistBatch::changed(UIN.into(), epoch, vec![thread("200", &[("2001", "c sửa")])], order.clone());
    let mut slot = Some(retry.merge(next, 0));
    write_from(&mut slot, &mut cache).unwrap();
    assert!(slot.is_none() && retry.kept().is_none());
    assert_eq!(texts(UIN, "100"), [("1001".into(), "a sửa".into()), ("1002".into(), "b".into())]);
    assert_eq!(texts(UIN, "200"), [("2001".into(), "c sửa".into())]);

    // A batch of the old turn, still kept after the switch, is dropped by the writer.
    fail_writes(UIN, true);
    let stale = PersistBatch::changed(UIN.into(), epoch, vec![thread("100", &[("1002", "lượt cũ")])], order.clone());
    let mut slot = Some(retry.merge(stale, 0));
    assert!(write_from(&mut slot, &mut cache).is_err());
    retry.keep(slot.take().expect("kept"), 0);
    fail_writes(UIN, false);
    zalo_rust::account_manager::set_active_uin("987654321");
    let other_epoch = zalo_rust::account_manager::account_epoch();
    let other = PersistBatch::full("987654321".into(), other_epoch, vec![thread("300", &[("3001", "d")])]);
    let merged = retry.merge(other, 0);
    assert_eq!(merged.uin, "987654321");
    assert!(merged.threads.iter().all(|t| t.id == "300"), "nothing of the old account rides along");
    assert!(retry.kept().is_none());
    let mut slot = Some(merged);
    write_from(&mut slot, &mut cache).unwrap();
    assert_eq!(texts("987654321", "100"), Vec::<(String, String)>::new());
    assert_eq!(texts(UIN, "100")[1].1, "b", "the old turn's batch was not written");

    let mut late = Some(PersistBatch::changed(UIN.into(), epoch, vec![thread("100", &[("1002", "muộn")])], order));
    assert_eq!(write_from(&mut late, &mut cache).unwrap(), 0);
    assert!(late.is_none(), "a superseded turn's batch is dropped, not kept");
    assert_eq!(texts(UIN, "100")[1].1, "b");
}
