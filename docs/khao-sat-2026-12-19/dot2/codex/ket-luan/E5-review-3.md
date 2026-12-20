| Round-1 item | Status | Evidence |
|---|---|---|
| #1 Startup reconciliation | **Fixed** | `src/gui.rs:3966` |
| #2 Record before waiting, including early rejection | **Fixed** | `src/gui/worker.rs:3994,6955` |
| #3 Refuse transmission after recording failure | **Fixed** | `src/gui/worker.rs:6959` |
| #4 Preserve rows on cancellation/panic | **Fixed** | `src/outbox.rs:193` |
| #5 Serialize reconciliation and exclude live sends | **Fixed** | `src/outbox.rs:262` |
| #6 Preserve recovery text and existing drafts | **Not fixed** | Findings 1–4 below |
| #7 Revalidate account/generation before sending | **Fixed** | Includes fallback guard at `src/gui/worker.rs:7007` |
| #8 Suppress ambiguous link fallback | **Fixed** | `src/chat.rs:4892` |
| #9 Match outgoing direction and thread | **Fixed** | `src/outbox.rs:242` |
| #10 Avoid current-version schema writes | **Fixed** | `src/outbox.rs:53` |
| #13 Redact message bodies from Debug | **Fixed** | `src/outbox.rs:229` |
| #15 Restore parser documentation | **Fixed** | `src/chat.rs:4664` |

Round-2 blockers #1 and #4 are fixed. The transactional recovery addresses the original #2/#3 cases, but introduces the remaining problems below. Round-2 should-fix #5 remains partially addressed.

1. **Blocker — Switching threads during recovery can erase the durable text.**  
   [src/gui.rs:4958](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:4958>), [src/gui.rs:5368](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:5368>)  
   Recovery saves the draft and deletes the outbox row before displaying its result. Switching away while that result is pending queues a save of the still-empty composer, deleting the recovered draft. The result handler then restores RAM but skips persistence because `saved == text`. Exiting leaves neither durable copy.  
   **Fix:** Coordinate thread-switch saves with pending recovery, or retain the outbox row until the GUI accepts the result and its final draft is durably saved.

2. **Should-fix — Delayed reports can resurrect explicitly discarded or retried text.**  
   [src/outbox.rs:336](<C:/X1 Gen7 _ Document/1807zalo-e5/src/outbox.rs:336>)  
   A reconciliation can fetch a row before the user discards its echo, then report it after acknowledgement deletes that row. `recover_to_draft` never checks whether the row still exists: it creates a draft and returns `Restored` even when its DELETE affects zero rows.  
   **Fix:** Read and validate the current outbox row inside the recovery transaction; a missing row must produce no draft.

3. **Should-fix — Stale recovery replies permanently suppress retries within the process.**  
   [src/gui.rs:4904](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:4904>), [src/gui.rs:8540](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:8540>)  
   The client ID enters `outbox_restored` before recovery completes. If switching accounts makes an `Occupied` or error reply stale, the guard discards it before removing that ID. Returning to the account repeatedly skips recovery at line 4889, even after the occupied draft is cleared.  
   **Fix:** Clear pending bookkeeping for stale replies too, and distinguish pending recovery from completed restoration.

4. **Should-fix — A reply-only draft is incorrectly treated as empty.**  
   [src/outbox.rs:341](<C:/X1 Gen7 _ Document/1807zalo-e5/src/outbox.rs:341>)  
   Existing drafts may contain an empty body and a nonempty `reply_ref`. Recovery overwrites their body while retaining that unrelated reply reference, then deletes the outbox row. This violates the policy that an existing draft waits unchanged.  
   **Fix:** Treat either text or a reply reference as an occupied draft, in SQLite and the GUI checks.

5. **Should-fix — Recovery tests still miss GUI interleavings.**  
   [tests/send_queue_regressions.rs:320](<C:/X1 Gen7 _ Document/1807zalo-e5/tests/send_queue_regressions.rs:320>)  
   The new transactional tests are useful, but GUI wiring remains checked through source strings. Add behavioral coverage for pending recovery followed by thread switching, stale replies, and acknowledgement before delayed recovery.

All 14 invariants and `git diff --check` passed. In-memory SQLite probes corroborated the recovery findings. Cargo tests and Clippy were not run to preserve read-only operation. Deferred #11/#12 did not affect the verdict. No files were changed.

VERDICT: FAIL
