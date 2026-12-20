//! E7/W4: the Telegram bridge records each delivered update at once, moves its offset only
//! over settled updates (a failure mid-batch is not stepped over), gives a failing update up
//! after a bounded number of attempts without marking it seen, treats a failed attachment as
//! not delivered, and in a dry run never moves the offset nor writes anything.

use std::collections::HashMap;
use zalo_rust::store::MessageStore;
use zalo_rust::tg_bridge::{tg_send_outcome, TgCheckpoint, TgOutcome, TgProgress, TG_MAX_ATTEMPTS};

#[derive(Default)]
struct Fake {
    kv: HashMap<String, String>,
    writes: usize,
    fail_writes: bool,
    fail_reads: bool,
}

impl TgCheckpoint for Fake {
    fn read(&self, key: &str) -> anyhow::Result<Option<String>> {
        if self.fail_reads {
            anyhow::bail!("disk I/O error");
        }
        Ok(self.kv.get(key).cloned())
    }
    fn write(&mut self, key: &str, value: &str) -> anyhow::Result<()> {
        if self.fail_writes {
            anyhow::bail!("disk full");
        }
        self.writes += 1;
        self.kv.insert(key.to_string(), value.to_string());
        Ok(())
    }
}

impl Fake {
    fn offset(&self) -> Option<&str> {
        self.kv.get("tg_offset").map(String::as_str)
    }
    fn seen(&self, key: &str) -> bool {
        self.kv.contains_key(&format!("tgseen-{key}"))
    }
}

fn live(store: &Fake) -> TgProgress {
    TgProgress::load(Some(store), false).expect("load")
}

fn settle(p: &mut TgProgress, store: &mut Fake, id: i64, key: &str, o: TgOutcome) -> anyhow::Result<bool> {
    p.settle(Some(store), id, key, o)
}

#[test]
fn each_delivery_is_saved_before_the_next_update_so_a_stop_loses_nothing() {
    let mut store = Fake::default();
    let mut p = live(&store);
    p.begin_batch();
    settle(&mut p, &mut store, 10, "c:1", TgOutcome::Delivered).expect("settle");
    assert!(store.seen("c:1"));
    assert_eq!(store.offset(), Some("11"));
    drop(p);
    let restarted = live(&store);
    assert_eq!(restarted.offset(), 11, "a stop here resumes after the delivered update");
    assert!(restarted.already_handled(Some(&store), 10, "c:1").expect("read"));
}

#[test]
fn a_failure_mid_batch_holds_the_offset_and_later_deliveries_are_not_sent_twice() {
    let mut store = Fake::default();
    let mut p = live(&store);
    p.begin_batch();
    settle(&mut p, &mut store, 10, "c:1", TgOutcome::Delivered).expect("1");
    settle(&mut p, &mut store, 11, "c:2", TgOutcome::Failed).expect("2");
    settle(&mut p, &mut store, 12, "c:3", TgOutcome::Delivered).expect("3");
    assert_eq!(p.offset(), 11, "update 11 is asked for again");
    assert_eq!(store.offset(), Some("11"));
    assert!(store.seen("c:1") && store.seen("c:3") && !store.seen("c:2"));

    p.begin_batch();
    assert!(!p.already_handled(Some(&store), 11, "c:2").expect("read"));
    settle(&mut p, &mut store, 11, "c:2", TgOutcome::Delivered).expect("retry");
    assert!(p.already_handled(Some(&store), 12, "c:3").expect("read"), "redelivered 12 is skipped");
    settle(&mut p, &mut store, 12, "c:3", TgOutcome::Skipped).expect("skip");
    assert_eq!(p.offset(), 13);
}

#[test]
fn skipped_updates_move_the_offset_and_are_not_marked() {
    let mut store = Fake::default();
    let mut p = live(&store);
    p.begin_batch();
    settle(&mut p, &mut store, 5, "", TgOutcome::Skipped).expect("a");
    settle(&mut p, &mut store, 6, "c:9", TgOutcome::Skipped).expect("b");
    assert_eq!(p.offset(), 7);
    assert!(!store.seen("c:9"));
}

#[test]
fn a_given_up_update_is_skipped_by_offset_only_and_never_marked_seen() {
    let mut store = Fake::default();
    let mut p = live(&store);
    for round in 1..=TG_MAX_ATTEMPTS {
        p.begin_batch();
        let gave_up = settle(&mut p, &mut store, 20, "c:5", TgOutcome::Failed).expect("settle");
        if round < TG_MAX_ATTEMPTS {
            assert!(!gave_up);
            assert_eq!(p.offset(), 0, "round {round}");
        } else {
            assert!(gave_up);
            assert_eq!(p.offset(), 21);
        }
    }
    assert!(!store.seen("c:5"), "seen means reached Zalo");
    assert!(!p.already_handled(Some(&store), 20, "c:5").expect("read"));
}

#[test]
fn a_success_clears_the_retry_count() {
    let mut store = Fake::default();
    let mut p = live(&store);
    for _ in 1..TG_MAX_ATTEMPTS {
        p.begin_batch();
        settle(&mut p, &mut store, 1, "c:1", TgOutcome::Failed).expect("fail");
    }
    p.begin_batch();
    settle(&mut p, &mut store, 1, "c:1", TgOutcome::Delivered).expect("ok");
    p.begin_batch();
    assert!(!settle(&mut p, &mut store, 2, "c:1", TgOutcome::Failed).expect("fail again"), "counting starts over");
}

#[test]
fn a_dry_run_never_moves_the_offset_and_writes_nothing() {
    let mut store = Fake::default();
    store.kv.insert("tg_offset".into(), "40".into());
    let mut p = TgProgress::load(Some(&store), true).expect("load");
    p.begin_batch();
    for (id, o) in [(40, TgOutcome::Skipped), (41, TgOutcome::Delivered), (42, TgOutcome::Failed)] {
        assert!(!p.already_handled(Some(&store), id, "c:x").expect("read"));
        p.settle(Some(&mut store), id, "c:x", o).expect("settle");
    }
    assert_eq!(p.offset(), 40, "Telegram is never told the updates were consumed");
    assert_eq!(store.writes, 0);
    assert!(p.already_handled(Some(&store), 41, "c:x").expect("read"), "a preview is not shown twice");
    let mut none = TgProgress::load(None, true).expect("no store");
    none.settle(None, 1, "c:y", TgOutcome::Delivered).expect("no store needed");
    assert_eq!(none.offset(), 0);
}

#[test]
fn a_failed_seen_write_holds_the_offset_and_still_blocks_a_resend_in_this_run() {
    let mut store = Fake::default();
    let mut p = live(&store);
    p.begin_batch();
    store.fail_writes = true;
    assert!(settle(&mut p, &mut store, 10, "c:1", TgOutcome::Delivered).is_err());
    store.fail_writes = false;
    settle(&mut p, &mut store, 11, "c:2", TgOutcome::Delivered).expect("later");
    assert_eq!(p.offset(), 0, "nothing is stepped over unrecorded");
    assert_eq!(store.offset(), None);
    assert!(store.seen("c:2"));
    assert!(p.already_handled(Some(&store), 10, "c:1").expect("read"), "this run remembers it was sent");
}

#[test]
fn a_failed_offset_write_does_not_move_the_offset() {
    let mut store = Fake::default();
    let mut p = live(&store);
    p.begin_batch();
    store.fail_writes = true;
    assert!(settle(&mut p, &mut store, 10, "", TgOutcome::Skipped).is_err());
    assert_eq!(p.offset(), 0);
}

#[test]
fn storage_reads_are_checked() {
    let mut store = Fake::default();
    store.kv.insert("tg_offset".into(), "not a number".into());
    assert!(TgProgress::load(Some(&store), false).is_err(), "a corrupt offset is not read as 0");
    store.kv.clear();
    store.fail_reads = true;
    assert!(TgProgress::load(Some(&store), false).is_err());
    let p = TgProgress::load(None, false).expect("fresh");
    assert!(p.already_handled(Some(&store), 1, "c:1").is_err(), "a failed read is not 'unseen'");
}

#[test]
fn a_failed_attachment_is_not_delivered_even_with_a_caption() {
    assert_eq!(tg_send_outcome(Some(false), None), TgOutcome::Failed);
    assert_eq!(tg_send_outcome(Some(false), Some(true)), TgOutcome::Failed, "the caption alone never counts");
    assert_eq!(tg_send_outcome(Some(true), None), TgOutcome::Delivered);
    assert_eq!(tg_send_outcome(None, Some(true)), TgOutcome::Delivered);
    assert_eq!(tg_send_outcome(None, Some(false)), TgOutcome::Failed);
    assert_eq!(tg_send_outcome(None, None), TgOutcome::Skipped);
}

#[test]
fn the_history_store_is_a_checked_checkpoint() {
    let mut s = MessageStore::open(":memory:").expect("store");
    let mut p = TgProgress::load(Some(&s), false).expect("load");
    p.begin_batch();
    p.settle(Some(&mut s), 3, "c:1", TgOutcome::Delivered).expect("settle");
    assert_eq!(s.thread_kv_get_checked("__bridge", "tg_offset").expect("read").as_deref(), Some("4"));
    assert!(s.thread_kv_get_checked("__bridge", "tgseen-c:1").expect("read").is_some());
    assert_eq!(TgProgress::load(Some(&s), false).expect("reload").offset(), 4);
}

#[test]
fn the_dry_run_store_is_opened_without_creating_anything() {
    let dir = std::env::temp_dir().join(format!("e7-tg-dry-{}", std::process::id()));
    let path = dir.join("missing.db");
    assert!(MessageStore::open_read_only(path.to_str().expect("utf8")).is_err());
    assert!(!path.exists(), "no database file appears");
    assert!(!dir.exists());
}

#[test]
fn a_dry_run_on_an_older_database_without_the_kv_table_reads_an_empty_checkpoint() {
    let legacy = MessageStore::open_read_only(":memory:").expect("legacy store without thread_data");
    assert!(TgCheckpoint::read(&legacy, "tg_offset").is_err(), "live reads stay strict");
    let view = zalo_rust::tg_bridge::ReadOnlyCheckpoint::new(
        MessageStore::open_read_only(":memory:").expect("legacy"),
    )
    .expect("view");
    let mut p = TgProgress::load(Some(&view), true).expect("dry load");
    assert_eq!(p.offset(), 0);
    assert!(!p.already_handled(Some(&view), 7, "c:1").expect("no table is not an error"), "the preview is printed");
    p.settle(None, 7, "c:1", TgOutcome::Delivered).expect("dry settle");
    let mut view = view;
    assert!(view.write("tg_offset", "8").is_err(), "the dry-run view never writes");
}
