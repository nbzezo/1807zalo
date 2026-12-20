| Scoped item | Status | Evidence |
|---|---|---|
| #1 Startup reconciliation | **Fixed** | `src/gui.rs:3974` queues recovery before refresh. |
| #2 Record before lane waiting, including early rejection | **Fixed** | `src/gui/worker.rs:3994,6956` |
| #3 Refuse transmission after recording failure | **Fixed** | `src/gui/worker.rs:6959` returns without sending. |
| #4 Preserve rows on cancellation/panic | **Fixed** | `src/outbox.rs:193` only removes live tracking. |
| #5 Serialize reconciliation and exclude live sends | **Fixed** | Lock and transaction at `src/outbox.rs:262`. |
| #6 Preserve recovered text and existing drafts | **Fixed** | Transactional recovery at `src/outbox.rs:335`; pending-send protection at `src/gui.rs:5095`; displayed recovery persisted at `src/gui.rs:4970`. |
| #7 Recheck account and generation before sending | **Fixed** | `src/gui/worker.rs:1360,7001,7007`, including link fallback. |
| #8 Suppress ambiguous link fallback | **Fixed** | `src/chat.rs:4892` |
| #9 Match thread and outgoing direction | **Fixed** | `src/outbox.rs:242` |
| #10 Avoid current-version schema writes | **Fixed** | Early return at `src/outbox.rs:69`. |
| #13 Redact message bodies from Debug | **Fixed** | Custom formatter at `src/outbox.rs:229`. |
| #15 Restore parser documentation | **Fixed** | `src/chat.rs:4664` |

The round-4 blocker is fixed: sending different text during pending recovery preserves the recovered draft. The documentation nit is also fixed at `src/gui.rs:2586`.

New findings:

- **Blocker:** None found within scope.
- **Should-fix:** None new.
- **Nit:** None new.

Reviewed the tracked diff and all three untracked files against `fe8205d`. All 14 invariants and `git diff --check` passed. In-memory probes using source SQL passed recovery/send, occupied-draft, rollback, and acknowledgement cases. Deferred H items did not affect the verdict.

Cargo tests, builds, Clippy, and live GUI/network behavior were not run; no files were changed.

VERDICT: PASS
