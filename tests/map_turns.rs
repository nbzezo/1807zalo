//! Loading a large map stops as soon as another is asked for.

use std::future::pending;

use zalo_rust::app_core::map_turns::MapTurns;

#[tokio::test]
async fn only_the_map_asked_for_last_is_loaded() {
    let turns = MapTurns::default();
    let (first, second, third) = (turns.next(), turns.next(), turns.next());
    assert_eq!(first.during(pending::<()>()).await, None, "it was given up, however long it takes");
    assert_eq!(second.during(async { 2 }).await, None, "it does not even begin");
    assert_eq!(third.during(async { 3 }).await, Some(3));
}

#[tokio::test]
async fn a_map_being_loaded_is_given_up_when_the_next_is_asked_for() {
    let turns = MapTurns::default();
    let loading = tokio::spawn(turns.next().during(pending::<()>()));
    tokio::task::yield_now().await;
    assert!(!loading.is_finished());
    let _next = turns.next();
    assert_eq!(loading.await.expect("loading ended"), None);
}

#[tokio::test]
async fn the_last_map_comes_after_the_worker_let_go_of_the_turns() {
    let turns = MapTurns::default();
    let turn = turns.next();
    drop(turns);
    assert_eq!(turn.during(async { 1 }).await, Some(1));
}
