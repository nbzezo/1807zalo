| Round-1 S item | Status | Assessment |
|---|---|---|
| #1 Shared attempt generation; newest attempt publishes | **Not fixed** | Installation is guarded, but queued GUI events can survive replacement. See findings below. |
| #2 Atomic session installation and poll replacement | **Fixed** | Both run under the session lock without network awaits (`src/gui/worker.rs:1205–1229`). |
| #3 Initial poll uses the captured generation | **Fixed** | Both login paths retain and lock their installed generation (`src/gui/worker.rs:5050–5055,8971–8976`). |
| #4 Existing regression checks and R6 | **Fixed** | Source assertions match the revised installation; all 14 repository invariants pass. |
| #6 Missing login information reports failure | **Fixed** | Errors, missing data and non-object data reach the failure handler (`src/gui/worker.rs:8896–8902`). |

Round-2 recheck: **#2 not fixed; #3 not fully fixed; #4 fixed.** The shared-cookie-jar issue remains deferred and does not affect this verdict.

1. **Blocker — Queued success can restore an account after a newer QR request clears it.**  
   [src/gui/worker.rs:1227](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:1227>), [src/gui.rs:6606](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui.rs:6606>)

   After the GUI drains events, QR attempt A can enqueue `LoginSuccess` while the user clicks “Dùng mã QR khác.” Request B then clears the worker session at `worker.rs:4869`. On the next frame, A’s untagged success sets `is_logged_in = true` and reactivates A, although the worker is signed out awaiting B. B’s QR events do not undo that login state.

   Moving the send inside the lock orders sends but does not validate delayed consumption. **Fix:** attach the installed generation/attempt to `LoginSuccess`, reject retired events in the GUI, and test this queued-success/replacement sequence.

2. **Should-fix — Queued QR failures can still clear password progress.**  
   [src/gui/worker.rs:1242](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:1242>), [src/gui.rs:6582](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui.rs:6582>)

   A QR failure can enter the queue while its ticket is current, after event draining but before password submission in that frame. Cancelling QR and expiring its display cannot remove that queued event. The next frame consumes it unconditionally and clears the newer password attempt’s `login_in_progress`.

   **Fix:** carry attempt ownership through progress/failure events and validate it when consumed. Add a regression covering an event queued before replacement.

No additional findings or nits. `python -B scripts/check_invariants.py` and `git diff --check HEAD` passed. Cargo tests were not run under the read-only constraint; regression anchors were checked from source. No files were modified.

VERDICT: FAIL
