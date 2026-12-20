| Round-1 item | Status | Evidence |
|---|---|---|
| #1 Startup reconciliation | **Fixed** | `src/gui.rs:3974` |
| #2 Record before waiting, including early rejection | **Fixed** | `src/gui/worker.rs:3994,6956` |
| #3 Stop when recording fails | **Fixed** | `src/gui/worker.rs:6959` |
| #4 Preserve rows on cancellation/panic | **Fixed** | `src/outbox.rs:193` |
| #5 Serialize reconciliation and exclude live sends | **Fixed** | `src/outbox.rs:262` |
| #6 Durable recovery without overwriting existing drafts | **Not fixed** | Remaining data-loss case below |
| #7 Recheck account/generation, including fallback | **Fixed** | `src/gui/worker.rs:1360,7007` |
| #8 Suppress ambiguous link fallback | **Fixed** | `src/chat.rs:4892` |
| #9 Match thread and outgoing direction | **Fixed** | `src/outbox.rs:242` |
| #10 Avoid current-version schema writes | **Fixed** | `src/outbox.rs:69` |
| #13 Redact message text from Debug | **Fixed** | `src/outbox.rs:229` |
| #15 Restore parser documentation | **Fixed** | `src/chat.rs:4664` |

The round-3 thread-switch, acknowledgement-marker, bookkeeping, and reply-only-draft fixes are present. Added tests cover those cases, but miss another recovery interleaving.

1. **Blocker — Sending while recovery is pending can erase the recovered text.**  
   [src/gui.rs:5071](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:5071>), [src/gui.rs:4964](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:4964>)

   Recovery is queued for old text R while the composer is empty. Before its result arrives, the user types and sends different text N. `send_with_echo` queues `clear_draft` after recovery. Recovery saves R and deletes its outbox row; the subsequent deletion removes R’s draft. When the result arrives for the open thread, `show_recovered_draft` restores R only in RAM. Quitting or switching accounts then loses R.

   **Fix:** Make send-triggered draft clearing respect pending recovery, preserving recovered text that was not part of the submitted message. Add a behavioral regression for recovery → send different text → draft deletion → recovery reply.

2. **Nit — Message-event documentation now describes `recovery_key`.**  
   [src/gui.rs:2577](<C:/X1 Gen7 _ Document/1807zalo-e5/src/gui.rs:2577>)

   Move the existing “Events that change loaded messages” documentation back above `changes_message_data`.

All 14 invariants and `git diff --check` passed. An in-memory SQL probe reproduced finding 1. Cargo tests and Clippy were not run to preserve read-only operation. Deferred H items did not affect the verdict; no files were changed.

VERDICT: FAIL
