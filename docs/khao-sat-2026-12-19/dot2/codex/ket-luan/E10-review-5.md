| Round-1 S item | Status | Assessment |
|---|---|---|
| #1 Shared attempt generation; newest attempt owns login | **Not fixed** | Retirement tracking still permits ghost sessions and wrong-account sign-out. |
| #2 Atomic session installation and poll replacement | **Fixed** | Both occur under one session guard without network awaits. |
| #3 Initial poll uses captured generation | **Fixed** | Both paths retain their installed generation; mute and archived synchronization check it. |
| #4 Existing regression checks and R6 | **Fixed** | Revised source assertions match; all 14 repository invariants pass. |
| #6 Missing login information reports failure | **Fixed** | Errors, absent data and non-object data produce a sanitized Vietnamese failure event. |

New findings, all **blockers within scope**:

1. **Password startup defeats retirement, preserving the round-4 ghost session.**  
   [worker.rs:2308](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:2308>), [worker.rs:8900](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:8900>)

   A installs; the GUI submits password B and discards A’s success. Processing B calls `abort_pending_login_tasks`, which clears `installed` without removing A’s session. The subsequent retirement request cannot match A. If B fails, A’s credentials and active session remain.

   **Fix:** Preserve the installed marker when cancelling authentication tasks. The regression at [login_attempt_regressions.rs:218](</C:/X1 Gen7 _ Document/1807zalo-e10/tests/login_attempt_regressions.rs:218>) skips this production clearing step; include it.

2. **A late retirement can sign out the account switched to.**  
   [login_attempt.rs:89](</C:/X1 Gen7 _ Document/1807zalo-e10/src/login_attempt.rs:89>), [worker.rs:2308](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:2308>), [worker.rs:4190](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:4190>)

   A publisher can pass its ownership check while holding the session lock. Concurrently, switching clears `installed` outside that lock. A then stores its marker and finishes publication despite cancellation. The switch subsequently installs C without clearing that restored marker. Retiring A now logs out C and deletes C’s live `session.json`.

   **Fix:** Clear installed ownership under the session lock when actually replacing or clearing the session. Add a barrier-controlled regression for this interleaving.

3. **Automatic retirement can delete the only legacy history copy.**  
   [worker.rs:4144](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:4144>), [worker.rs:1221](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:1221>), [account_manager.rs:476](</C:/X1 Gen7 _ Document/1807zalo-e10/src/account_manager.rs:476>)

   Installation ignores snapshot/migration errors. If legacy-history migration fails—for example, because the disk fills—retiring that installation still unconditionally removes the root history database, WAL and SHM through `clear_thread_and_legacy_caches_in`. Superseding a login can therefore destroy unmigrated history.

   **Fix:** Separate in-memory cleanup from legacy-file deletion. Retirement should preserve history files unless successful migration is established.

No additional should-fix or nit findings. The shared cookie jar remains deferred.

Invariants, `git diff --check HEAD`, and independent source assertions passed. Two in-memory scheduling traces confirmed findings 1–2. Cargo tests were not run under the read-only constraint. No files were modified.

VERDICT: FAIL
