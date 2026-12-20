## Blockers

1. **Reminders are acknowledged before they are displayed.** `src/gui.rs:8768–8774`, `src/gui.rs:9899–9905`, `src/gui.rs:10092–10096`

   `show_toast()` only updates in-memory state. The GUI processes events even when parked in the Windows tray or locked, where the reminder banner is never rendered. The worker can delete the reminder before the user sees it. Exiting or switching accounts then loses it permanently.

   **Fix:** Retain the originating `AccountStamp` with pending reminders and acknowledge them after rendering, following `src/gui/personal_notes.rs:376–379`. Test locked, parked, switched and same-UIN re-login scenarios.

2. **Telegram dry-run consumes real updates.** `src/tg_bridge.rs:853,952–971`

   Dry-run produces `Skipped` outcomes and advances the in-memory offset. The next `getUpdates` call confirms those updates on Telegram's servers, permanently removing them from subsequent live runs. The [Telegram Bot API documentation](https://core.telegram.org/bots/api#getupdates) confirms this behavior.

   **Fix:** Never advance the polling offset during dry-run. Use a separate in-memory preview deduplication set or perform a single preview poll.

3. **Dry-run still writes account history and thread caches.** `src/tg_bridge.rs:747,758,796,868`, `src/chat.rs:8455–8456`

   `poll_new_messages()` calls `persist_account_threads_and_summary()` internally. Guarding the explicit `save_threads_cache()` call does not prevent those writes. `MessageStore::open()` also creates or migrates databases.

   **Fix:** Separate polling from persistence and use genuinely read-only database access during dry-run. Test with a fake poller and a write-counting storage implementation.

4. **Failed media delivery can be recorded as successful.** `src/tg_bridge.rs:886–950`

   When an attachment download, quota check or upload fails, a nonempty caption falls through to the text sender. Successful caption delivery sets `sent_ok`, advances the offset and marks the attachment seen. The attachment is permanently lost.

   **Fix:** Track attachment delivery independently. Only classify a requested media update as delivered after successful attachment delivery. Test failed media with and without captions.

5. **Bridge cancellation and storage failures can duplicate delivered messages.** `src/tg_bridge.rs:868–871,964–977`

   Successful updates remain unrecorded until the entire batch finishes. Cancellation during a later send loses earlier delivery records. Furthermore, SQLite read errors are treated as unseen messages, and all checkpoint write errors are ignored. A failed earlier update then causes successful later messages to be resent.

   **Fix:** Persist each successful delivery immediately, use `thread_kv_get_checked()`, handle checkpoint failures explicitly and publish the next offset only after its checkpoint succeeds. Test cancellation between updates and injected SQLite failures.

6. **Adding an account bypasses the persistence wait.** `src/gui.rs:12243–12271`, `src/gui/worker.rs:3820–3825,3999–4002`

   `begin_add_account()` clears the active UIN before waiting for outstanding writes. Pending batches subsequently fail the activation check and are counted as settled despite being discarded. Returning to the same UIN cannot recover them because its epoch has changed.

   **Fix:** Route account deactivation through a bounded worker-side persistence barrier before clearing the active identity. Cover add-account cancellation and same-UIN re-login.

7. **Non-Windows quit bypasses the new exit barrier.** `src/gui/modals.rs:1270–1274`, `src/gui.rs:9716–9720`

   The profile-menu quit action calls `std::process::exit(0)` directly, preventing `on_exit()` from running. Outstanding writes can still be lost.

   **Fix:** Remove the immediate process exit and use the normal framework shutdown path.

## Should-fix

8. **Pending login tasks remain active during the new five-second wait.** `src/gui/worker.rs:4060–4076`

   A cancelled add-account login can complete and save credentials while the switch waits. The previous implementation aborted these tasks immediately.

   **Fix:** Cancel pending QR and password tasks before awaiting persistence. Guard login publication against cancellation and test delayed completion during a switch.

9. **Exhausted retries are marked as delivered.** `src/tg_bridge.rs:674–678`, `tests/tg_bridge_progress_regressions.rs:50`

   The design permits abandoning an update after five failures, but the implementation also writes its `tgseen` marker. This conflicts with the plan's success-only marking requirement.

   **Fix:** Keep terminal failures separately identifiable from successful delivery and update the regression assertion accordingly.

10. **Reminder handling blocks the GUI and leaves stale cached rows.** `src/gui.rs:5385–5408,8758`, `src/gui/worker.rs:3987–3995`

    The GUI opens SQLite twice before acknowledgement, potentially encountering the five-second busy timeout. The claimed reminder is still present during this refresh, and successful acknowledgement sends no cache update.

    **Fix:** Remove the synchronous refresh from the delivery path. Return an account-stamped acknowledgement result and update the cached reminder list in memory.

11. **The regression tests verify source spelling instead of runtime behavior.** `tests/message_reminder_ack_regressions.rs:52`, `tests/persist_ticket_regressions.rs:35`, `tests/tg_bridge_progress_regressions.rs:66`

    These assertions pass despite the hidden-display, dry-run and shutdown bypasses above.

    **Fix:** Add behavioral tests using pure state transitions, fake transports, in-memory SQLite and controlled worker channels. Include cancellation, storage failure and activation changes.

## Nit

12. **Documentation is attached to the wrong declarations.** `src/store.rs:116–121`, `src/tg_bridge.rs:622–626`

    The original item and bridge-loop documentation now describes the newly inserted constant and enum. Move it back to the corresponding declarations.

## Verification

Reviewed the complete uncommitted diff against `fe8205d`, all three untracked test files, the implementation plan and E7 design note.

- All 14 repository invariants passed.
- `git diff --check` passed.
- No newly introduced credential exposure in logs or `Debug`, additional `#[allow]`, or wire/cipher modifications found.
- Cargo tests and compilation were not run because this was a strictly read-only review.

VERDICT: FAIL
