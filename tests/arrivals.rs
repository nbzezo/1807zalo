//! Which events reach the list, and what is taken out of a batch before it is merged.

use zalo_rust::app_core::events::GuiEvent;
use zalo_rust::app_core::model::arrivals::{admit, batch_mut, hold_deleting, Admitted, DeleteMarks, Turn};
use zalo_rust::app_core::model::delivery::Delivery;
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::tombstone::{MessageKey, TombstoneRecord, Tombstones};

const ME: &str = "100000001";

fn turn() -> Turn<'static> {
    Turn { uin: ME, epoch: 3, worker_epoch: 3, switching: false, signed_in: true }
}

fn thread(id: &str, messages: &[&str]) -> Thread {
    let messages = messages.iter().map(|id| ChatMessage {
        id: (*id).into(),
        text: format!("tin {id}"),
        ts: 1_784_000_000_000,
        ..ChatMessage::default()
    });
    Thread { id: id.into(), name: id.into(), messages: messages.collect(), ..Thread::default() }
}

fn startup(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::StartupThreadsLoaded { account: account.into(), epoch, threads: vec![thread("1", &["a"])] }
}

fn sync(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::SyncThreadsUpdated { account: account.into(), epoch, threads: vec![thread("1", &["a"])] }
}

fn live(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::LiveThreadsUpdated { account: account.into(), epoch, threads: vec![thread("1", &["a"])] }
}

fn history(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::HistoryThreadsLoaded {
        threads: vec![thread("1", &["a"])],
        account_uin: account.into(),
        epoch,
        user_initiated: true,
        window_edge_ts: Some(7),
    }
}

fn friends(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::FriendsLoaded { account: account.into(), epoch, ids: Default::default() }
}

fn outcome(event: GuiEvent, turn: &Turn) -> &'static str {
    match admit(event, turn) {
        Admitted::Take(_) => "take",
        Admitted::Hold(_) => "hold",
        Admitted::Drop => "drop",
    }
}

fn plain(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::ThreadsUpdated { account: account.into(), epoch, threads: vec![thread("1", &["a"])] }
}

fn mutes(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::MuteSnapshotSynced { account: account.into(), epoch, mute_map: Default::default() }
}

fn mute_changes(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::MuteEventsReceived { account: account.into(), epoch, events: Vec::new() }
}

fn pins(account: &str, epoch: u64) -> GuiEvent {
    GuiEvent::PinnedSnapshotSynced { account: account.into(), epoch, pinned_ids: Default::default() }
}

type Made = fn(&str, u64) -> GuiEvent;

const BATCHES: [Made; 5] = [startup, sync, live, history, plain];
const OTHERS: [Made; 4] = [friends, mutes, mute_changes, pins];

#[test]
fn only_events_of_the_turn_on_screen_are_taken() {
    for event in BATCHES.into_iter().chain(OTHERS) {
        assert_eq!(outcome(event(ME, 3), &turn()), "take");
        assert_eq!(outcome(event("100000002", 3), &turn()), "drop", "another account");
        assert_eq!(outcome(event(ME, 2), &turn()), "drop", "an earlier turn");
        assert_eq!(outcome(event(ME, 3), &Turn { worker_epoch: 4, ..turn() }), "drop", "the worker moved on");
        assert_eq!(outcome(event("", 3), &Turn { uin: "", ..turn() }), "drop", "nobody is on screen");
    }
    assert_eq!(outcome(GuiEvent::LoggedOut, &Turn { worker_epoch: 4, ..turn() }), "take");
}

#[test]
fn the_stored_list_of_an_expired_account_stays_when_a_login_starts_a_new_turn() {
    let expired = Turn { worker_epoch: 4, signed_in: false, ..turn() };
    assert_eq!(outcome(startup(ME, 3), &expired), "take");
    assert_eq!(outcome(startup("100000002", 3), &expired), "drop");
    assert_eq!(outcome(sync(ME, 3), &expired), "drop");
}

#[test]
fn batches_wait_while_another_account_is_being_opened() {
    let switching = Turn { switching: true, ..turn() };
    for event in BATCHES {
        assert_eq!(outcome(event(ME, 3), &switching), "hold");
        assert_eq!(outcome(event("100000002", 3), &switching), "drop");
        assert_eq!(outcome(event(ME, 2), &switching), "drop");
    }
    for event in OTHERS {
        assert_eq!(outcome(event(ME, 3), &switching), "drop");
    }
}

#[test]
fn a_stored_or_synced_list_becomes_a_plain_batch_and_keeps_how_it_came() {
    let event = startup(ME, 3);
    let delivery = Delivery::of(&event);
    assert!(delivery.startup && !delivery.live && !delivery.history);
    let Admitted::Take(mut event) = admit(event, &turn()) else { panic!("taken") };
    assert!(matches!(event, GuiEvent::ThreadsUpdated { .. }));
    assert_eq!(batch_mut(&mut event).map(|batch| batch.len()), Some(1));

    let delivery = Delivery::of(&history(ME, 3));
    assert!(delivery.history && delivery.user_initiated && delivery.window_edge == Some(7));
    assert!(Delivery::of(&live(ME, 3)).live);
    assert!(batch_mut(&mut friends(ME, 3)).is_none());
}

#[test]
fn deleted_messages_do_not_come_back_with_a_batch() {
    let mut marks = DeleteMarks::default();
    marks.set(ME, 3, Tombstones::default());
    marks.add_keys(&[MessageKey::new("a", "")]);
    marks.load(ME, 3);
    let mut batch = vec![thread("1", &["a", "b"])];
    marks.drop_deleted(&mut batch, &[]);
    let left: Vec<_> = batch[0].messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(left, ["b"], "asking again in the same turn keeps the marks");
}

#[test]
fn a_finished_delete_empties_the_list_and_closes_the_conversation() {
    let mut marks = DeleteMarks::default();
    marks.set(ME, 3, Tombstones::default());
    let mut list = vec![thread("1", &["a", "b"]), thread("2", &["c"])];
    let record = TombstoneRecord {
        thread_ids: vec!["1".into()],
        hide_empty: true,
        keys: vec![MessageKey::new("a", ""), MessageKey::new("b", "")],
        ..TombstoneRecord::default()
    };
    assert!(marks.absorb(&record, &mut list));
    assert_eq!((list[0].messages.len(), list[1].messages.len()), (0, 1));
    assert!(!marks.absorb(&record, &mut list), "nothing is left to drop");

    let mut batch = vec![thread("1", &["a"]), thread("2", &["c"])];
    marks.drop_deleted(&mut batch, &list);
    assert_eq!(batch.len(), 2, "a conversation on screen is not closed");
    let mut batch = vec![thread("1", &["a"]), thread("2", &["c"])];
    marks.drop_deleted(&mut batch, &[]);
    assert_eq!(batch.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["2"]);
}

#[test]
fn messages_of_a_conversation_being_deleted_go_into_the_held_copy() {
    let mut held = thread("1", &["a"]);
    let mut batch = vec![thread("1", &["b"]), thread("2", &["c"]), thread("1", &["d"])];
    hold_deleting(&mut batch, std::iter::once(&mut held));
    assert_eq!(batch.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["2"]);
    let mut kept: Vec<_> = held.messages.iter().map(|m| m.id.as_str()).collect();
    kept.sort_unstable();
    assert_eq!(kept, ["a", "b", "d"]);
}
