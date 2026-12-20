Round-1 S items, including the owner’s decision on #8:

| Item | Status | Evidence |
|---|---|---|
| #1 Startup recovery | **Fixed** | Authenticated startup queues reconciliation at `src/gui.rs:3958`. |
| #2 Persist before waiting | **Not fixed** | Early command rejection still bypasses persistence; finding 1. |
| #3 Refuse sends when recording fails | **Fixed** | Recording errors return before transmission at `src/gui/worker.rs:6928`. |
| #4 Preserve rows on cancellation/panic | **Fixed** | `LiveSend::drop` only removes live tracking at `src/outbox.rs:175`. |
| #5 Serialize reconciliation and exclude live sends | **Fixed** | Transaction and live-send lock at `src/outbox.rs:244`; unresolved rows remain. |
| #6 Preserve recovery text and existing drafts | **Not fixed** | GUI acknowledgement can lose text or overwrite a saved draft; findings 2–3. |
| #7 Revalidate account/generation before sending | **Not fixed** | Initial requests are checked, but link fallback bypasses revalidation; finding 4. |
| #8 No fallback after ambiguous link failure | **Fixed** | Ambiguous errors return without text fallback at `src/chat.rs:4873`. |
| #9 Match outgoing message and thread | **Fixed** | Lookup requires matching client ID, thread and outgoing direction. |
| #10 Avoid same-version schema writes | **Fixed** | Current-version early return in `src/outbox.rs:53`. |
| #13 Redact message bodies from `Debug` | **Fixed** | Custom formatter at `src/outbox.rs:211`. |
| #15 Restore parser documentation | **Fixed** | Documentation is above the parser at `src/chat.rs:4664`. |

Findings from round 2, ordered by severity:

1. **Blocker — Account switching can discard accepted text before recording (#2).**  
   At [src/gui/worker.rs:3959](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui/worker.rs:3959>), the common filter rejects `SendMessage` before `begin_outbox`. The GUI sets `SWITCH_IN_PROGRESS` immediately when queuing a switch (`src/gui.rs:12209`), so a previously queued send can hit this filter. Its draft is already cleared, and its failure event may be discarded after switching accounts.  
   **Fix:** Persist accepted text commands before this rejection path, retaining a failed row for their original account.

2. **Blocker — Acknowledgement can delete the only durable copy (#6).**  
   At [src/gui.rs:8448](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:8448>), marking an echo counts as acceptance, although unconfirmed echoes are excluded from storage (`src/store.rs:5290`). Restoring the active composer or edit stash also writes only RAM (`src/gui.rs:4889`). The subsequent acknowledgement deletes the outbox row, so quitting or switching accounts loses the text. For inactive threads, a failed draft-write job likewise does not stop the separately queued acknowledgement.  
   **Fix:** Make durable recovery storage and acknowledgement one successful transaction. Retain the row when persistence fails or text is only displayed in memory.

3. **Blocker — Recovery can overwrite an existing persisted draft (#6).**  
   [src/gui.rs:4873](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:4873>) checks only `draft_map`. That map starts empty and is cleared on account changes; recovery does not load the persisted draft first. `persist_draft` then uses unconditional `set_draft`, overwriting existing text and acknowledging the recovered row. This violates the owner’s draft policy.  
   **Fix:** Check and conditionally save the draft in SQLite. If an existing draft occupies the destination, leave both it and the outbox row unchanged.

4. **Blocker — Link fallback can transmit after an account change (#7).**  
   The check at `src/gui/worker.rs:6969` precedes the initial link request. If that request returns a definite refusal after an account switch or credential replacement, [src/chat.rs:4892](<C:/X1 Gen7 _ Document/1807zalo-e5/src/chat.rs:4892>) sends the fallback using the old session without another check.  
   **Fix:** Revalidate before the fallback POST, either through a per-attempt guard or by moving fallback orchestration into the worker.

5. **Should-fix — Recovery tests still do not exercise the GUI handoff.**  
   [tests/send_queue_regressions.rs:320](<C:/X1 Gen7 _ Document/1807zalo-e5/tests/send_queue_regressions.rs:320>) checks source ordering, without proving durable recovery. Add behavioral tests for occupied persisted drafts, draft-write failure, volatile echoes/composers, early switch rejection, and a delayed link refusal followed by an account change.

All 14 invariants and `git diff --check` passed. In-memory SQLite probes reproduced draft overwrite and deletion after a failed draft write. Cargo tests and Clippy were not run to preserve read-only operation. Deferred #11/#12 were not treated as blockers.

VERDICT: FAIL
