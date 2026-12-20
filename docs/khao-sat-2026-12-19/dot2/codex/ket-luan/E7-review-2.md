| Round-1 S item | Result |
|---|---|
| #1 Acknowledge after actual display | **Not fixed:** the banner’s invisible sizing frame can trigger acknowledgement. |
| #2 Dry-run must not advance offset | **Fixed:** dry-run settlement preserves the polling offset. |
| #3 Dry-run must not write DB/cache | **Fixed:** polling skips persistence and database connections open read-only. |
| #4 Failed media must not count as delivered | **Fixed:** attachment failure stays failed; captions cannot substitute for delivery. |
| #5 Immediate checkpoints and checked reads | **Fixed as specified in revision 2:** each delivery is checkpointed immediately; errors hold the offset. |
| #7 Non-Windows quit | **Fixed:** profile-menu quit now follows framework shutdown through `on_exit`. |
| #8 Cancel logins before waiting | **Fixed:** QR/password cancellation precedes the persistence wait. |
| #9 Abandonment must not mark seen | **Fixed:** exhausted retries advance the offset without writing `tgseen`. |
| #12 Misplaced documentation | **Fixed:** comments describe the intended declarations. |

The concurrent `claimed_at` migration fix is present: after a failed `ALTER`, it checks whether another connection added the column. Deferred H items #6 and #10 do not affect this verdict.

**Blocker — remaining S #1**

[src/gui/workspace.rs:12745](</C:/X1 Gen7 _ Document/1807zalo-e7/src/gui/workspace.rs:12745>): **The first banner frame can acknowledge an invisible reminder.** In the installed egui 0.29.1 implementation, a newly created `Area` renders its first sizing frame with an invisible UI and requests repaint. That frame does not require `will_discard()` to be true, so `drawn` can pass and queue deletion before the banner appears. A crash or account switch before the next frame can lose the reminder.

Capture `ui.is_visible()` and `!ui.is_sizing_pass()` inside the banner closure, and require those alongside the existing checks before acknowledging. Add a headless egui test covering the first sizing frame and subsequent visible frame.

**Should-fix — new regression**

[src/tg_bridge.rs:1039](</C:/X1 Gen7 _ Document/1807zalo-e7/src/tg_bridge.rs:1039>): **Dry-run previews disappear on older databases without `thread_data`.** Read-only opening correctly avoids creating that table, but the checked seen lookup then fails before printing the preview. Dry-run settlement records the update as previewed, so subsequent polls suppress it permanently for that run.

For dry-run, detect the absent table and treat it as an empty checkpoint without migrating anything. Keep live-mode reads strict. Add an in-memory legacy-schema regression.

All 14 invariants and `git diff --check` passed. Reviewed the complete diff and all four untracked files. Cargo builds/tests and GUI execution were not run; the review remained read-only.

VERDICT: FAIL
