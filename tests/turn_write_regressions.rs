//! A2 / F-T7-2: a poll or refresh result is written only while the turn that fetched it is
//! still current, checked under the account storage lock. Pure helpers plus a source scan.

use std::cell::Cell;
use zalo_rust::account_manager::AccountStamp;
use zalo_rust::turn::{stamp_is_active, write_if_current};

#[test]
fn write_runs_only_for_the_current_turn() {
    let ran = Cell::new(0);
    assert_eq!(write_if_current(|| true, || { ran.set(ran.get() + 1); 7 }), Some(7));
    assert_eq!(write_if_current(|| false, || { ran.set(ran.get() + 1); 8 }), None);
    assert_eq!(ran.get(), 1, "a superseded turn writes nothing");
}

#[test]
fn a_then_b_then_a_drops_the_first_turn() {
    let a1 = AccountStamp::new("111", 1);
    let a3 = AccountStamp::new("111", 3);
    assert!(stamp_is_active(&a1, &a1));
    assert!(!stamp_is_active(&a1, &a3), "same account, newer activation");
    assert!(!stamp_is_active(&a1, &AccountStamp::new("222", 2)));
    assert!(!stamp_is_active(&AccountStamp::new("", 1), &AccountStamp::new("", 1)), "never while signed out");
}

#[test]
fn the_check_runs_inside_the_storage_lock() {
    let held = Cell::new(false);
    let r = write_if_current(
        || {
            held.set(zalo_rust::chat::with_account_storage_lock(|| true));
            true
        },
        || 1,
    );
    assert_eq!(r, Some(1));
    assert!(held.get(), "re-entrant lock: the check and the write share one section");
}

fn worker() -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app_core/worker.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

#[test]
fn gui_polls_never_save_inside_the_network_call() {
    let w = worker();
    assert!(!w.contains("crate::chat::poll_new_messages(\n"), "first poll after login fetches only");
    assert!(!w.contains("crate::chat::poll_gui_messages(&s"), "refresh fetches only");
    assert_eq!(w.matches("crate::chat::poll_new_messages_without_saving(").count(), 2);
    assert_eq!(w.matches("persist_poll_result_if_current(&poll_gen, &uin, login_epoch, &list);").count(), 2);
    let helper = w.split("fn persist_poll_result_if_current(").nth(1).expect("helper");
    let helper = &helper[..helper.find("\n}\n").expect("end")];
    assert!(helper.contains("crate::turn::write_if_current("));
    assert!(helper.contains("POLL_STATE.is_current(gen)") && helper.contains("crate::account_manager::active_stamp()"));
    let refresh = w.split("let polled = crate::chat::poll_gui_messages_without_saving(").nth(1).expect("refresh poll");
    let install = refresh.find("ps.install_refreshed(").expect("cursor install");
    let persist = refresh.find("persist_poll_result_if_current(&gen, &refresh_uin, req_epoch, &list);").expect("refresh persist");
    assert!(install < persist, "persisted after the cursor checks, under its own turn check");
}

fn src(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

fn body_of<'a>(text: &'a str, head: &str) -> &'a str {
    let rest = text.split(head).nth(1).unwrap_or_else(|| panic!("missing {head}"));
    &rest[..rest.find("\n}\n").unwrap_or(rest.len())]
}

static LIVE_TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(5);

fn live_turn() -> u64 {
    LIVE_TURN.load(std::sync::atomic::Ordering::SeqCst)
}

#[tokio::test]
async fn call_commands_of_a_replaced_session_are_dropped() {
    let session = tokio::sync::Mutex::new(
        zalo_rust::session::Session::new(false, false, false).expect("session"),
    );
    assert!(zalo_rust::call::session_for_turn(&session, 5, live_turn).await.is_some());
    LIVE_TURN.store(6, std::sync::atomic::Ordering::SeqCst);
    assert!(
        zalo_rust::call::session_for_turn(&session, 5, live_turn).await.is_none(),
        "a same-UIN relogin ends the turn the command was issued in"
    );
    assert!(zalo_rust::call::session_for_turn(&session, 6, live_turn).await.is_some());
}

#[test]
fn call_engine_checks_the_turn_where_it_clones_the_session() {
    let c = src("src/call.rs");
    let helper = body_of(&c, "pub async fn session_for_turn(");
    let lock = helper.find("session.lock().await").expect("lock");
    let check = helper.find("live_turn() != turn").expect("turn check");
    let clone = helper.find("g.clone()").expect("clone");
    assert!(lock < check && check < clone, "check and clone in one lock section");
    for variant in ["MakeCall", "AnswerCall", "SetMediaState", "InviteGroupMembers"] {
        let decl = c.split(&format!("    {variant} {{\n")).nth(1).expect("variant");
        assert!(decl[..decl.find('}').unwrap_or(0)].contains("turn: u64"), "{variant} carries its turn");
    }
    assert!(c.contains("ControlEvent { origin: crate::account_manager::AccountStamp, turn: u64, ev: Value }"));
    assert_eq!(c.matches("session_for_turn(&session, turn, live_turn).await").count(), 3);
    assert_eq!(c.matches("session_for_turn(&session, event_turn, live_turn).await").count(), 1);
    assert!(c.contains("turn: event_turn,"), "a synthesised event keeps the turn it came from");
    let make = c.split("CallEngineCmd::MakeCall {\n                        origin: call_origin,").nth(1).expect("make");
    let lock = make.find("let mut s_lock = session.lock().await;").expect("make lock");
    let check = make.find("if live_turn() != turn {").expect("make check");
    assert!(lock < check && check < make.find("s_lock.clone()").expect("make clone"));
}

#[test]
fn auto_reply_and_call_turns_come_from_the_poll_that_saw_them() {
    let w = worker();
    let helper = body_of(&w, "pub(crate) async fn session_for_turn(");
    assert!(helper.find("POLL_STATE.is_current(turn)").expect("check") < helper.find("sl.clone()").expect("clone"));
    let send = w.split("WorkerCmd::SendAutoReply { origin, turn, to_id, text, is_group } => {").nth(1).expect("handler");
    assert!(send[..400].contains("session_for_turn(&session_clone, &origin, &turn, \"auto-reply send\")"));
    assert!(w.contains("WorkerCmd::SendAutoReply { origin: origin.clone(), turn: turn.clone(), to_id, text, is_group }"));
    assert_eq!(w.matches("auto_reply_incoming(\n").count(), 2);
    assert!(w.contains("&ws_turn,\n") && w.contains("&gen,\n                                        &temp_threads,"));
    assert!(w.contains("let ws_link_gen = l.identity.generation;"));
    assert!(w.contains("ws_link_gen,\n                                                    voip_ev,"));
    assert!(w.contains("ctrl_turn,\n                                            ev,"));
    assert!(w.contains("live_link_generation,\n                ));"), "the engine reads the live turn");
}

#[test]
fn mute_and_archived_subtasks_use_the_callers_turn() {
    let w = worker();
    for f in [
        "sync_mute_snapshot_for_session(",
        "sync_archived_chat_status_for_session(",
        "sync_archived_chat_list_for_session(",
        "spawn_archived_chat_sync_for_session(",
    ] {
        let body = body_of(&w, &format!("fn {f}"));
        assert!(body.contains("activation_gen: u64"), "{f} takes the captured activation");
        assert!(!body.contains("account_epoch()"), "{f} must not read the epoch at run time");
    }
}

#[test]
fn unreachable_reports_carry_their_account() {
    let g = src("src/gui.rs");
    assert!(src("src/app_core/events.rs").contains("SessionUnreachable { origin: crate::account_manager::AccountStamp, reason: String },"));
    let guard = g.split("GuiEvent::SessionUnreachable { ref origin, .. }").nth(1).expect("guard");
    assert!(guard[..200].contains("!crate::account_bind::result_applies(origin"));
    assert_eq!(worker().matches("GuiEvent::SessionUnreachable {").count(), 2);
}
