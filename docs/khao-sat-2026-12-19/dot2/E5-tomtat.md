Task E5 (round 2 of a native Rust Zalo client): per-thread FIFO send lanes and a durable outbox so messages are not lost or duplicated. Branch feat/thread-send-queue from fe8205d, uncommitted.
Change:
- Send lanes keyed by (account, thread) keep order.
- The text is recorded in a SQLite outbox (schema v2, migrated in a transaction, no write when current) before queuing, including sends dropped by the switch filter. If recording fails, nothing is sent.
- Rows are settled explicitly; cancellation or panic leaves them pending.
- Reconcile is serialized and transactional, skips live sends, and matches only outgoing messages in the same thread.
- Unresolved text is restored into the draft in one transaction with the outbox update, never overwriting an existing draft (including reply-only drafts); a thread switch or send during a pending recovery cannot erase it.
- Account, epoch and generation are re-checked right before the send and before the link fallback.
- Owner decision #8: an ambiguous link-send failure (timeout, transport, 5xx) no longer falls back to a text resend; it becomes DeliveryUnknown. Payload bytes are unchanged.
Process: design reviewed by Codex. tests/send_queue_regressions.rs has 30 tests (:memory: SQLite, paused time), red first. Codex code review took 5 rounds: rounds 2–4 found deeper draft-recovery interleavings, each fixed; round 5 (gpt-6.1-sol) VERDICT PASS, no findings. Deferred by owner decision: wipe coordination and the preview cache after logout. Known limit: GUI interleavings are tested at store/helper level, not by driving the GUI.
Checks in an isolated worktree: invariants 0; clippy clean; cargo test 1331 passed, 1 failed. The failure is a timing-only location_map test (500 ms limit in a debug build) untouched by this branch; it fails on every branch while the machine is loaded.
Owner rule: commit locally after Codex PASS and jev approval, then merge into local main; no push.
