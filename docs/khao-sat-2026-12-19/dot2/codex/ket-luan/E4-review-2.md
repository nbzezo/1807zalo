Round-1 S items:

| Item | Status | Evidence |
|---|---|---|
| #1 File ownership and collisions | **Fixed** | Both paths use `create_new`; collisions preserve existing files. Cleanup owns only the reserved paths (`src/download.rs:237`). |
| #2 Account isolation | **Fixed** | Both dispatch sites stamp the request. Session-lock validation checks account, switching state, and generation; session replacement cancels registered downloads (`src/gui/worker.rs:10581`, `src/gui/worker.rs:1190`). |
| #3 Header timeout and cancellation | **Fixed** | Initial and resume requests share a cancellable 30-second header wait. Session-lock acquisition is cancellable; publication checks cancellation (`src/download.rs:438`, `src/download.rs:592`). |
| #4 Safe resume | **Fixed** | Requires a strong ETag, sends `If-Range`, checks the complete range and total, and rejects incomplete bodies (`src/download.rs:414`, `src/download.rs:519`). |
| #5 Cleanup on task cancellation | **Fixed** | File, registration, and completion guards handle future drop, including reservation results abandoned during `spawn_blocking` (`src/download.rs:201`, `src/download.rs:351`, `src/gui/worker.rs:10524`). |
| #6 Terminal disk errors | **Fixed** | Write and flush failures return disk errors; resume requires a successful flush (`src/download.rs:491`, `src/download.rs:533`). |
| #7 Signed URLs in errors | **Fixed** | Both HTTP error paths call `without_url()`; `DownloadError::Debug` prints categories only (`src/gui/worker.rs:10550`, `src/download.rs:61`). |
| #8 Bounded notices | **Not fully fixed** | The stack is capped and IDs are stable, but individual rows still expand vertically as described below. |

Remaining findings by severity:

- **Should-fix — A single notice consumes the entire 132 px allowance.** [`src/gui/workspace.rs:6300`](</C:/X1 Gen7 _ Document/1807zalo-e4/src/gui/workspace.rs:6300>) still calls `controls::notice`, whose centered horizontal layouts fill the available height (`src/gui/controls.rs:452`). The first download therefore occupies approximately the whole viewport, pushing subsequent cancellation controls behind scrolling. Allocate a compact, bounded row before calling the helper, or use a dedicated compact notice layout. Add a layout regression checking one and three downloads.

No new blockers found.

Reviewed the tracked diff and both untracked files against `fe8205d` and design revision 2. All 14 invariants and `git diff --check` passed. Builds and Cargo tests were not run to preserve read-only operation.

VERDICT: PASS
