| Round-1 S item | Status | Assessment |
|---|---|---|
| #1 Shared attempt generation; newest attempt publishes | **Not fixed** | Queued events are filtered, but replacing an installed login can leave the GUI and worker inconsistent. See blocker below. |
| #2 Atomic session installation and poll replacement | **Fixed** | Installation, generation replacement and activation share one session guard, without network awaits. |
| #3 Initial poll uses the captured generation | **Fixed** | Both paths retain their installed generation; mute and archived synchronization also check ownership. |
| #4 Regression checks and R6 | **Fixed** | Revised source assertions match the implementation; all 14 repository invariants pass. |
| #6 Missing login information reports failure | **Fixed** | Errors, missing data and non-object data produce a Vietnamese failure event and repaint. |

The two specific round-3 findings are fixed: queued success and QR failure events now carry tickets checked before GUI state changes.

**New findings**

1. **Blocker — Failed password replacement can leave an invisible authenticated session.**  
   [src/gui.rs:12058](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui.rs:12058>), [src/gui.rs:6317](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui.rs:6317>), [src/gui/worker.rs:9015](</C:/X1 Gen7 _ Document/1807zalo-e10/src/gui/worker.rs:9015>)

   After event draining, QR attempt A can install its session and enqueue success before the user submits password attempt B that frame. B invalidates A’s ticket, so the GUI drops A’s success. If B fails, its failure handler leaves A’s installed session, active identity and saved credentials intact. The GUI remains signed out while the worker remains authenticated as A.

   Make replacement retire an installed but unacknowledged attempt, or reconcile the GUI with the retained session on failure. Add an offline regression for **A installs → B submitted → A success discarded → B fails**, checking both GUI and shared-session state.

No additional should-fix or nit findings. The shared cookie jar remains deferred.

Repository invariants and `git diff --check HEAD` passed. The blocker’s sequence was checked against source with an in-memory state trace. Cargo tests were not run under the read-only constraint. No files were modified.

VERDICT: FAIL
