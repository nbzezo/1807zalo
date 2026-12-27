//! Scripts of conversations: what belongs to one is never shown, stored or run in another.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::app_core::model::thread_scripts::{
    add_template, clear_log, delete, enable, log_line, run_try_out_in, sends, ThreadScripts, TRIGGERS,
};
use zalo_rust::app_core::worker::WorkerCmd;
use zalo_rust::chat::Thread;
use zalo_rust::store::MessageStore;
use zalo_rust::store_reads::{run as read, StoreRead, StoreReadKind};
use zalo_rust::store_writes::{run as write, StoreWriteKind};
use zalo_rust::thread_script::{builtin_templates, OutboxMsg, ScriptLog, ScriptWrite};

fn memory() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn change(kind: StoreWriteKind) -> ScriptWrite {
    match kind {
        StoreWriteKind::Script(change) => change,
        other => panic!("{other:?}"),
    }
}

/// Bring the list of `id` up to date.
fn list(model: &mut ThreadScripts, store: &MessageStore, id: &str) {
    let Some(kind) = model.read_due(id) else { return };
    let StoreRead::ThreadScripts { thread_id, ticket, scripts, logs } = read(kind, store, "").unwrap() else {
        panic!("wrong read");
    };
    model.came(&thread_id, ticket, Ok((scripts, logs)));
}

/// Two conversations with a script each, the first one shown.
fn two() -> (ThreadScripts, MessageStore) {
    let (mut model, mut store) = (ThreadScripts::default(), memory());
    store.save_thread_script("a", "của a", "log(\"a\");", "manual", "", true).unwrap();
    store.save_thread_script("b", "của b", "log(\"b\");", "manual", "", true).unwrap();
    model.show("a");
    list(&mut model, &store, "a");
    list(&mut model, &store, "b");
    (model, store)
}

#[test]
fn a_script_stays_in_its_conversation() {
    let (mut model, mut store) = two();
    let (of_a, of_b) = (model.scripts("a")[0].id, model.scripts("b")[0].id);
    assert_eq!(model.scripts("a").len(), 1);
    model.edit("a", of_b);
    assert_eq!(model.panel("a").unwrap().editing_id, None, "not a script of this conversation");
    assert!(model.try_out("a", of_b).is_none() && model.try_out("b", of_b).is_none(), "b is not on screen");
    model.edit("a", of_a);
    model.show("b");
    assert!(model.save("a").is_err() && model.try_draft("a").is_none() && model.panel_mut("a").is_none());
    assert!(model.panel("b").is_none_or(|panel| panel.code.is_empty()));
    assert!(model.try_draft("b").is_some());
    model.show("a");
    assert_eq!(model.panel("a").unwrap().code, "log(\"a\");", "the draft waited");
    assert!(write(&enable("a", of_b, false), &mut store).is_err());
    let _ = write(&delete("a", of_b), &mut store);
    assert!(store.list_thread_scripts("b").first().is_some_and(|script| script.enabled));
}

#[test]
fn a_read_that_was_overtaken_is_dropped() {
    let (mut model, store) = (ThreadScripts::default(), memory());
    let ticket = |kind| match kind {
        Some(StoreReadKind::ThreadScripts { ticket, .. }) => ticket,
        other => panic!("{other:?}"),
    };
    let first = ticket(model.read_due("a"));
    assert!(model.read_due("a").is_none() && model.is_loading("a"));
    model.may_have_changed("a");
    let second = ticket(model.read_due("a"));
    let old = vec![Default::default()];
    model.came("a", first, Ok((old, Vec::new())));
    assert!(model.is_loading("a") && model.scripts("a").is_empty());
    model.came("a", second, Err("busy".into()));
    assert!(!model.is_loading("a"));
    model.forget_thread("a");
    model.came("a", second, Ok((vec![Default::default()], Vec::new())));
    assert!(model.scripts("a").is_empty());
    drop(store);
}

#[test]
fn saving_keeps_a_script_that_is_off() {
    let (mut model, mut store) = two();
    let id = model.scripts("a")[0].id;
    write(&enable("a", id, false), &mut store).unwrap();
    model.edit("a", id);
    model.panel_mut("a").unwrap().name = "tên mới".into();
    let kind = model.save("a").unwrap();
    write(&kind, &mut store).unwrap();
    let stored = &store.list_thread_scripts("a")[0];
    assert_eq!((stored.name.as_str(), stored.enabled), ("tên mới", false));
    assert_eq!(model.written(&change(kind), true), Some(("Đã lưu script".into(), false)));
    assert_eq!(model.panel("a").unwrap().tab, 0);
    list(&mut model, &store, "a");
    assert_eq!(model.scripts("a")[0].name, "tên mới");
}

#[test]
fn a_save_needs_a_name_and_code() {
    let mut model = ThreadScripts::default();
    model.show("a");
    assert_eq!(model.panel("a").unwrap().trigger, "manual", "also before anything was opened");
    model.write_new("a");
    assert_eq!(model.panel("a").unwrap().trigger, TRIGGERS[0]);
    assert_eq!(model.save("a").unwrap_err(), "⚠️ Nhập tên script trước khi lưu");
    model.panel_mut("a").unwrap().name = "x".into();
    assert_eq!(model.save("a").unwrap_err(), "⚠️ Script rỗng — chưa lưu");
    model.panel_mut("a").unwrap().code = "1".into();
    let kind = model.save("a").unwrap();
    let failed = model.written(&change(kind.clone()), false).unwrap();
    assert_eq!(failed, ("⚠️ Lưu thất bại (lỗi DB)".into(), true));
    assert_eq!(model.panel("a").unwrap().tab, 1, "the text is still there");
}

#[test]
fn a_late_answer_closes_only_the_editor_it_is_about() {
    let (mut model, _store) = two();
    let id = model.scripts("a")[0].id;
    model.write_new("a");
    *model.panel_mut("a").unwrap() =
        zalo_rust::script_panel::ScriptPanel { tab: 1, name: "mới".into(), code: "1".into(), ..Default::default() };
    let saved = change(model.save("a").unwrap());
    model.edit("a", id);
    model.answer("a", true);
    model.written(&saved, true);
    assert_eq!(model.panel("a").unwrap().editing_id, Some(id), "another script was opened meanwhile");
    let gone = change(model.delete_edited("a").unwrap());
    model.show("b");
    assert_eq!(model.written(&gone, true), Some(("Đã xóa script".into(), false)));
    model.show("a");
    assert_eq!(model.panel("a").map(|panel| panel.tab), Some(0));
}

#[test]
fn text_that_is_not_stored_is_dropped_only_when_the_user_agrees() {
    let (mut model, mut store) = two();
    let id = model.scripts("a")[0].id;
    let code = |model: &ThreadScripts| model.panel("a").unwrap().code.clone();
    model.write_new("a");
    model.write_new("a");
    assert!(!model.is_asking("a"), "nothing was typed");
    model.panel_mut("a").unwrap().code = "đang viết".into();
    model.write_new("a");
    assert!(model.is_asking("a"));
    assert_eq!(code(&model), "đang viết");
    model.answer("a", false);
    assert_eq!((model.is_asking("a"), code(&model).as_str()), (false, "đang viết"));

    // Also by way of the list, and for another script.
    model.list("a");
    model.edit("a", id);
    assert!(model.is_asking("a"));
    model.answer("a", false);
    let panel = model.panel("a").unwrap();
    assert_eq!((panel.tab, panel.editing_id, panel.code.as_str()), (1, None, "đang viết"));
    model.edit("a", id);
    model.answer("a", true);
    assert_eq!(model.panel("a").unwrap().editing_id, Some(id));

    // A stored script counts as unsaved only once it was changed, and stays the same script.
    model.write_new("a");
    assert_eq!((model.is_asking("a"), model.panel("a").unwrap().editing_id), (false, None));
    model.edit("a", id);
    model.panel_mut("a").unwrap().code = "sửa dở".into();
    model.list("a");
    model.write_new("a");
    model.answer("a", false);
    assert_eq!(model.panel("a").unwrap().editing_id, Some(id));
    let kind = model.save("a").unwrap();
    write(&kind, &mut store).unwrap();
    model.written(&change(kind), true);
    model.write_new("a");
    assert_eq!((model.is_asking("a"), code(&model).as_str()), (false, ""), "it is stored");
}

#[test]
fn what_failed_is_told() {
    let mut model = ThreadScripts::default();
    let told = |model: &mut ThreadScripts, kind, ok| model.written(&change(kind), ok).map(|told| told.0);
    assert_eq!(told(&mut model, clear_log("a"), true).unwrap(), "Đã xóa log script");
    assert_eq!(told(&mut model, clear_log("a"), false).unwrap(), "⚠️ Xóa log script thất bại");
    assert_eq!(told(&mut model, delete("a", 1), false).unwrap(), "⚠️ Xóa script thất bại");
    assert_eq!(told(&mut model, enable("a", 1, true), true), None);
}

#[test]
fn templates_are_stored_with_a_trigger_that_works() {
    let (mut model, mut store) = (ThreadScripts::default(), memory());
    for (template, name, _, _) in builtin_templates() {
        let kind = add_template("a", template, name).unwrap();
        write(&kind, &mut store).unwrap();
        let told = model.written(&change(kind), true).unwrap();
        assert_eq!(told, (format!("Đã tạo script từ mẫu {name}"), false));
    }
    let stored = store.list_thread_scripts("a");
    assert_eq!(stored.len(), builtin_templates().len());
    assert!(stored.iter().all(|script| TRIGGERS.contains(&script.trigger.as_str())));
    assert!(stored.iter().any(|script| script.trigger == "on_interval" && script.trigger_arg == "60"));
    assert!(add_template("a", "không có", "x").is_none());
}

#[test]
fn a_trial_run_answers_in_its_own_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("scripts.db").to_string_lossy().into_owned();
    MessageStore::open(&db).unwrap();
    let mut model = ThreadScripts::default();
    model.show("a");
    model.write_new("a");
    model.panel_mut("a").unwrap().code = "send_queued(\"g\", \"chào\"); toast(\"xong\"); log(\"đã chạy\");".into();
    let threads: Vec<Thread> = [("a", false), ("g", true)]
        .map(|(id, is_group)| Thread { id: id.into(), is_group, ..Thread::default() })
        .into();
    let script = model.try_draft("a").unwrap();
    assert_eq!(model.panel("a").unwrap().output, "⏳ Đang chạy thử script…");
    let tried = run_try_out_in(&db, script, &threads);
    assert_eq!((tried.thread_id.as_str(), tried.toasts.len(), tried.outbox.len()), ("a", 1, 1));
    assert!(tried.output.contains("📤 1 tin đã xếp hàng gửi"), "{}", tried.output);
    assert!(tried.logs.iter().any(|log| log.name == "chạy-thử"), "{:?}", tried.logs);
    model.show("b");
    model.ran("a", tried.output.clone(), tried.logs, &threads);
    assert!(model.panel("b").is_none_or(|panel| panel.output.is_empty()));
    model.show("a");
    assert_eq!(model.panel("a").unwrap().output, tried.output);
    model.panel_mut("a").unwrap().code = "không phải rhai".into();
    let script = model.try_draft("a").unwrap();
    let failed = run_try_out_in(&db, script, &threads);
    assert!(failed.output.starts_with("❌ ") && failed.logs[0].level == "error");
    model.forget_thread("a");
    model.show("b");
    model.ran("a", "muộn".into(), failed.logs, &threads[1..]);
    model.show("a");
    assert!(model.panel("a").unwrap().output.is_empty() && model.logs("a").is_empty(), "it was deleted");
}

#[test]
fn a_message_goes_to_its_conversation_as_what_that_is() {
    let threads =
        [("a", false), ("g", true)].map(|(id, is_group)| Thread { id: id.into(), is_group, ..Thread::default() });
    let message = |id: &str| OutboxMsg { thread_id: id.into(), text: "chào".into() };
    let origin = AccountStamp::new("1".to_owned(), 1);
    let sent = sends(vec![message("g"), message("a")], &origin, &threads);
    let kinds: Vec<_> = sent
        .into_iter()
        .map(|send| match send {
            WorkerCmd::SendMessage { to_id, is_group, .. } => (to_id, is_group),
            _ => panic!("wrong command"),
        })
        .collect();
    assert_eq!(kinds, [("g".to_owned(), true), ("a".to_owned(), false)]);
}

#[test]
fn a_deleted_conversation_leaves_no_draft() {
    let (mut model, _store) = two();
    let id = model.scripts("a")[0].id;
    model.edit("a", id);
    model.forget_thread("a");
    model.show("a");
    assert!(model.panel("a").unwrap().code.is_empty() && model.scripts("a").is_empty());
}

#[test]
fn log_lines_are_short() {
    let log = |level: &str, msg: String| ScriptLog { level: level.into(), name: "x".into(), msg, ..Default::default() };
    assert_eq!(log_line(&log("info", "ok".into())), ("· [x] ok".into(), false));
    let (line, failed) = log_line(&log("error", "ă".repeat(300)));
    assert!(failed && line.starts_with("❌ [x] ") && line.chars().count() == 120);
}
