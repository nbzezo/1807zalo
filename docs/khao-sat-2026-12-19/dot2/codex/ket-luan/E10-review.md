## Blocker

1. **A superseded login can overwrite the current account.** `src/gui/worker.rs:4814–4858, 8797–8829`

   QR and password tasks only cancel previous attempts of their own kind. Both can now authenticate concurrently and publish unconditionally. An older attempt can finish last, overwrite `session.json`, replace the shared session and emit `LoginSuccess`. Calling `abort()` during an account switch also does not synchronously stop a running task.

   **Fix:** Use a shared login-attempt generation across both methods. Invalidate it on new attempts, switches, logout and credential wipes. Verify ownership under the session lock before committing credentials and activating the account. Remove the premature QR save at line 4826.

2. **Poll generation replacement is no longer atomic with session installation.** `src/gui/worker.rs:4815, 4851, 8812, 8822`

   `replace_poll_generation()` runs after the temporary guard has been released and before further network awaits. Background workers can capture old credentials with the new generation. Cancellation or failed login can also revoke the existing socket without installing a replacement session. This violates the invariant documented at lines 1178–1180.

   **Fix:** Install the session, replace both poll generations, capture the new generation and activate the UIN inside one short critical section, after successful authentication.

3. **A stale login can advance another session’s polling cursor.** `src/gui/worker.rs:4973–4978, 8914–8919`

   Initial polling retrieves `POLL_STATE.current()` after friends and groups have loaded. A newer login may already own that generation. The stale task then polls using its old session and modifies the newer cursor before any publication check. Same-UIN relogin is particularly vulnerable because `set_active_uin` only increments the epoch when the UIN changes (`src/account_manager.rs:158–164`).

   **Fix:** Retain the generation captured during installation. Use that handle for initial polling and verify generation identity alongside the account stamp before subsequent publication, including mute and archived-chat synchronization.

4. **Existing regression tests and the invariant gate fail.** `tests/generation_cell_regressions.rs:188–190`, `src/gui/worker.rs:4813, 8805`

   The existing generation test requires the previous session guard syntax, which the new tests explicitly forbid. I reproduced this conflict using read-only source checks. The invariant checker also reports **R6 — 1,239 comments against a limit of 1,238**.

   **Fix:** Update the existing regression to verify generation replacement inside the new publication critical section. Remove the redundant explanatory comments without increasing the ratchet.

## Should-fix

5. **The new tests do not exercise concurrency or cancellation.** `tests/login_lock_regressions.rs:14–39`

   The source checks pass despite the races above. They would also miss an equivalent long-lived guard with a different variable name.

   **Fix:** Add deterministic Tokio tests using in-memory synchronization barriers and fake login results. Cover competing QR/password attempts, cancellation before publication, account switching, same-UIN relogin, stale cursor writes and acquiring the session lock while authentication is suspended.

6. **Password authentication can leave the GUI permanently waiting.** `src/gui/worker.rs:8813–8814, 8953–8960`

   If password authentication succeeds but `get_login_info` fails or lacks `data`, the task exits without sending either success or failure. The GUI retains `login_in_progress = true`. This is a pre-existing failure path that remains uncovered.

   **Fix:** Emit `LoginFailed` with a Vietnamese, sanitized error and request repaint on both paths. Leave the existing session and poll generation intact.

## Verification

- Both modified login paths release the session mutex before network calls.
- No new GUI-thread blocking, secret logging, `Debug` exposure, cipher changes or wire-format changes found.
- `git diff --check` passed. The invariant checker failed R6.
- Cargo tests were not run under the strict read-only constraint. The existing regression conflict was verified directly from source.
- No files were modified.

VERDICT: FAIL
