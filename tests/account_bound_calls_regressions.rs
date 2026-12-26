//! Part 1b of the account-bound side-effects fix: calls belong to the account that started or
//! received them; switching is refused during a call. Source scans only (no network, no session).

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let a = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let b = s[a..].find(end).map(|b| a + b).unwrap_or_else(|| panic!("missing {end}"));
    &s[a..b]
}

#[test]
fn call_history_lines_are_stamped_notices_not_sent_messages() {
    let call = src("src/call.rs");
    assert!(!call.contains("GuiEvent::MessageSent"), "call.rs must not fake MessageSent");
    assert_eq!(call.matches("GuiEvent::CallNotice {").count(), 5);
    let gui = src("src/gui.rs");
    let handler = between(&gui, "GuiEvent::CallNotice { origin, thread_id, text, msg_id } => {", "GuiEvent::IncomingCall {");
    assert!(handler.contains("crate::account_bind::result_applies(&origin"));
}

#[test]
fn incoming_calls_carry_their_account() {
    let call = src("src/call.rs");
    assert!(call.contains("GuiEvent::IncomingCall {\n                                        origin:"));
    let gui = src("src/gui.rs");
    assert!(gui.contains("GuiEvent::IncomingCall { ref origin, .. }\n                if !crate::account_bind::result_applies("));
}

#[test]
fn call_state_and_engine_commands_are_stamped_and_checked() {
    let call = src("src/call.rs");
    let state = between(&call, "struct PureRustCallState {", "call_id: i64,");
    assert!(state.contains("origin: crate::account_manager::AccountStamp"));
    assert_eq!(call.matches("Some(PureRustCallState {\n").count(), 1, "incoming call");
    assert!(call.contains("Some(PureRustCallState {\n                                            origin: event_origin.clone(),"));
    let make = between(&call, "CallEngineCmd::MakeCall {\n                        origin: call_origin,", "let needs_uid");
    assert!(make.contains("crate::account_bind::may_act("));
    let answer = between(&call, "CallEngineCmd::AnswerCall {\n                        origin,", "let s_snap");
    assert!(answer.contains("if accept && owned_call_id.is_none() {"), "accept needs the call's own account; decline always allowed");
    assert!(call.contains("CallEngineCmd::SetMediaState {\n                        origin,"));
    assert_eq!(call.matches("guard.as_mut().filter(|st| st.origin == origin)").count(), 2);
}

#[test]
fn worker_drops_stale_call_commands() {
    let worker = src("src/app_core/worker.rs");
    let gate = between(&worker, "WorkerCmd::StartCall { ref origin, .. }", "WorkerCmd::StartCall {\n            origin,");
    for v in ["AnswerCall { ref origin, accept: true, .. }", "SetCallMediaState { ref origin, .. }", "InviteGroupCallMembers { ref origin, .. }"] {
        assert!(gate.contains(v), "{v}");
    }
    assert!(gate.contains("*origin != crate::account_manager::active_stamp()"));
    // Both frontends have the model build their commands, from the account they pass.
    let mut sites = 0;
    for p in [
        "src/app_core/model/calls.rs",
        "src/gui.rs",
        "src/gui/modals.rs",
        "src/gui/app_lock_ui.rs",
        "src/gpui_ui/views/calls.rs",
    ] {
        let s = src(p);
        for v in ["StartCall", "AnswerCall", "SetCallMediaState", "InviteGroupCallMembers"] {
            let pat = format!("WorkerCmd::{v} {{");
            for (i, _) in s.match_indices(&pat) {
                let tail: String = s[i + pat.len()..].chars().take(120).collect();
                assert!(tail.trim_start().starts_with("origin"), "{p}: {v} without origin");
                sites += 1;
            }
        }
    }
    assert_eq!(sites, 6, "every StartCall/AnswerCall/SetCallMediaState/InviteGroupCallMembers site is stamped");
}

#[test]
fn switching_is_refused_during_a_call() {
    let gui = src("src/gui.rs");
    let guard = between(&gui, "fn call_blocks_switch(&mut self) -> bool {", "\n    }\n");
    assert!(guard.contains("self.show_toast(calls::BUSY);"));
    assert_eq!(zalo_rust::app_core::model::calls::BUSY, "Đang có cuộc gọi, kết thúc cuộc gọi trước khi chuyển tài khoản.");
    let add = between(&gui, "pub(crate) fn begin_add_account(&mut self) {", "flush_personal_note");
    assert!(add.contains("self.call_blocks_switch()"));
    let switch = between(&gui, "if self.call_blocks_switch() { return; }\n        if !self.flush_personal_note() { return; }\n        self.account_switch_in_flight = true;", "WorkerCmd");
    assert!(!switch.is_empty());
}

#[test]
fn control_events_carry_the_polled_account() {
    let call = src("src/call.rs");
    assert!(call.contains("ControlEvent { origin: crate::account_manager::AccountStamp, turn: u64, ev: Value }"));
    let arm = between(&call, "CallEngineCmd::ControlEvent { origin: event_origin, turn: event_turn, ev: voip_ctrl } => {", "let act =");
    assert!(arm.contains("event_origin != crate::account_manager::active_stamp()"));
    assert!(!call.contains("origin: crate::account_manager::active_stamp(),"), "incoming state uses the event's stamp");
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("crate::account_manager::AccountStamp::new(ws_uin.clone(), ws_gen),"));
    assert!(worker.contains("crate::account_manager::AccountStamp::new(cur_uin.clone(), poll_gen),"));
}

#[test]
fn answer_touches_only_the_call_it_was_asked_to_answer() {
    let call = src("src/call.rs");
    let arm = between(&call, "CallEngineCmd::AnswerCall {\n                        origin,", "CallEngineCmd::SetMediaState {");
    assert!(arm.contains("st.origin == origin\r\n                                && Some(st.call_id) == owned_call_id".replace("\r\n", "\n").as_str()));
    assert!(arm.contains("if let Some(st) = guard.as_mut().filter(|st| !accept || owned(st)) {"));
    assert!(arm.matches("owned(st)").count() >= 6);
}

#[test]
fn media_and_invites_check_the_session_they_use() {
    let call = src("src/call.rs");
    for start in ["CallEngineCmd::SetMediaState {\n                        origin,", "CallEngineCmd::InviteGroupMembers { origin, turn, user_ids } => {"] {
        let arm = between(&call, start, "let mut guard");
        assert!(arm.contains("crate::account_bind::may_act("), "{start}");
    }
}

#[test]
fn hung_up_dials_never_install_or_publish() {
    let call = src("src/call.rs");
    assert_eq!(call.matches("if !install_dialed_call(&active_clone, &dial_gen_c, dial_gen_at, PureRustCallState {").count(), 2);
    assert!(!call.contains("*active_clone.lock().await = Some(PureRustCallState {"));
    let end = between(&call, "CallEngineCmd::EndCall => {", "let taken");
    assert!(end.contains("dial_gen.fetch_add(1"));
    assert!(call.matches("if !dial_live() {").count() >= 2);
}

#[test]
fn stale_call_windows_and_dialing_during_a_switch() {
    let gui = src("src/gui.rs");
    let start = between(&gui, "pub(super) fn start_outgoing_call(", "let can_cam");
    assert!(start.contains("self.send_gate_closed()"));
    let guard = between(&gui, "fn call_blocks_switch(&mut self) -> bool {", "\n    }\n");
    assert!(guard.contains("self.active_call = None;"), "an error-only call window is cleared on switch");
    let modals = src("src/gui/modals.rs");
    assert!(modals.contains("let retry_clicked = retry_clicked && crate::account_bind::send_allowed(self.account_switch_in_flight);"));
}

#[test]
fn cancelled_dials_stop_before_every_signal() {
    let call = src("src/call.rs");
    assert!(call.matches("if !dial_live() {").count() >= 6, "group signalling and probe steps are guarded");
    assert_eq!(call.matches("return Err((-1_i64, \"Cuộc gọi đã bị huỷ\".to_string()));").count(), 3, "401, probe, 416 per leg");
}

#[test]
fn answer_steps_recheck_the_owned_call() {
    let call = src("src/call.rs");
    let arm = between(&call, "CallEngineCmd::AnswerCall {\n                        origin,", "CallEngineCmd::SetMediaState {");
    assert!(arm.matches("call_still_owned(&active_clone, &owned).await").count() >= 6);
    assert!(arm.contains("if accept && !call_still_owned(&active_clone, &owned).await {"), "accepting 402 rechecked");
    let snap = between(arm, "let Some(s_snap) = session_for_turn(&session, turn, live_turn).await else {", "let owned =");
    assert!(snap.contains("crate::account_bind::may_act("), "accepting checks the session it signals with");
    assert!(arm.contains(".filter(|st| shown_call_id.is_none_or(|id| id == st.call_id))"));
}

#[test]
fn answers_name_the_call_on_screen() {
    let gui = src("src/gui.rs");
    assert!(gui.contains("self.ringing_call_id = Some(call_id);"));
    let answers = |p: &str| {
        let s = src(p);
        s.matches("call_id: self.ringing_call_id,").count()
            + s.matches("calls::answer(self.call_origin(), self.ringing_call_id, ").count()
    };
    let n: usize = ["src/gui/modals.rs", "src/gui/app_lock_ui.rs"].iter().map(|p| answers(p)).sum();
    assert_eq!(n, 5, "every AnswerCall site names the ringing call");
}

#[test]
fn switching_clears_leftover_calls_and_defers_the_new_accounts_ring() {
    let worker = src("src/app_core/worker.rs");
    let ok = between(&worker, "Ok((login, epoch)) => {", "remove_legacy_shared_caches");
    assert!(ok.contains("call_bridge.drop_stale_call();"));
    let call = src("src/call.rs");
    let drop_arm = between(&call, "CallEngineCmd::DropStale => {", "CallEngineCmd::EndCall => {");
    assert!(drop_arm.contains("st.origin != crate::account_manager::active_stamp()"));
    let gui = src("src/gui.rs");
    assert!(gui.contains("self.deferred_incoming_call = Some(event);"));
    let switched = between(&gui, "GuiEvent::AccountSwitched {\n                uin,", "let prev_uin = self.user_uin.clone();");
    assert!(switched.contains("self.event_tx.send(call)"));
}

#[test]
fn round_three_guards() {
    let call = src("src/call.rs");
    let retry = between(&call, "if r.get(\"status\").and_then(Value::as_i64) == Some(2) {", "resp_res =");
    assert!(retry.contains("if !dial_live() {"), "group retry checks the dial");
    let media = between(&call, "dispatch_send_signal(&s_snap, 12098, &req_12098_init)", "crate::media::set_group_srtp_key(");
    assert!(media.contains("if !dial_live() {"), "group media starts only for a live dial");
    assert!(call.contains("if crate::account_manager::active_stamp() != task_origin {"));
    assert!(call.contains("if is_vid_now && crate::account_manager::active_stamp() == origin_408 {"));
    assert!(call.contains("if !crate::account_bind::may_act(\n                            &event_origin,"), "control events check the session they use");
    let worker = src("src/app_core/worker.rs");
    assert_eq!(worker.matches("call_bridge.drop_stale_call();").count(), 3, "switch, QR login and logout");
    let gui = src("src/gui.rs");
    assert!(gui.contains("if state == \"free\" {\n                    self.deferred_incoming_call = None;"));
}
