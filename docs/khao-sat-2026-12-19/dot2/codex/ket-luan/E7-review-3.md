| Round-1 S item | Result |
|---|---|
| #1 Acknowledge after actual display | **Fixed:** visibility, sizing-pass, discarded-frame, tray, minimization, and account checks guard acknowledgement. |
| #2 Dry-run must not advance offset | **Fixed:** dry-run settlement preserves the polling offset. |
| #3 Dry-run must not write DB/cache | **Fixed:** polling skips persistence; database access is read-only. |
| #4 Failed media must not count as delivered | **Fixed:** attachment failure remains failed; captions cannot substitute for delivery. |
| #5 Immediate checkpoints and checked reads | **Fixed as specified in revision 2:** deliveries are checkpointed immediately; storage errors hold the offset. |
| #7 Non-Windows quit | **Fixed:** profile-menu quit follows framework shutdown through `on_exit`. |
| #8 Cancel logins before waiting | **Fixed:** QR/password tasks are aborted before the persistence wait. |
| #9 Abandonment must not mark seen | **Fixed:** exhausted retries advance by offset without writing `tgseen`. |
| #12 Misplaced documentation | **Fixed:** documentation describes the intended declarations. |

Both round-2 findings are fixed:

- **Invisible sizing frame:** [src/message_reminder_ack.rs:27](</C:/X1 Gen7 _ Document/1807zalo-e7/src/message_reminder_ack.rs:27>) requires `ui.is_visible()` and `!ui.is_sizing_pass()`. A headless egui regression covers the first and subsequent frames.
- **Legacy DB without `thread_data`:** [src/tg_bridge.rs:1181](</C:/X1 Gen7 _ Document/1807zalo-e7/src/tg_bridge.rs:1181>) treats the missing table as an empty dry-run checkpoint and rejects writes. An in-memory regression covers this case.

New findings: **no blockers, should-fix items, or nits found.** Deferred H items #6 and #10 do not affect the verdict.

Reviewed the complete diff against `fe8205d`, all four untracked files, and connected callers. All 14 invariants and `git diff --check` passed. Cargo builds/tests and GUI execution were not run; this remained read-only.

VERDICT: PASS
