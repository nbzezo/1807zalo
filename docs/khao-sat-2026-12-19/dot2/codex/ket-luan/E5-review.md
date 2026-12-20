## Blockers

1. **Normal application restart skips outbox recovery.** `src/gui.rs:3952–3955`, `6635–6637`, `7338–7340`  
   A valid saved session starts with `RefreshThreads`, bypassing both new reconciliation hooks. Interrupted sends can remain undiscovered indefinitely.  
   **Fix** — Trigger reconciliation during authenticated startup as well, before permitting retries.

2. **Queued messages can disappear before reaching the outbox.** `src/gui/worker.rs:6880–6890`, `src/gui.rs:4969`, `8402`  
   The GUI clears the draft immediately, but persistence happens only when the job reaches the front of its lane. Closing the app behind a slow send loses subsequent messages. Switching accounts also causes queued jobs to return stale failures that the GUI discards.  
   **Fix** — Persist each accepted message before it waits in the lane. Preserve unsent rows belonging to the original account when its activation becomes stale.

3. **Outbox recording failures still permit transmission.** `src/gui/worker.rs:1296–1306`, `6890`  
   A locked database, disk error, or unsupported schema produces a log entry and `recorded = false`. The network request proceeds without a durable record.  
   **Fix** — Return `Result<OutboxEntry>` and refuse transmission when recording fails. Report the failure in Vietnamese and retain the text.

4. **Cancellation and panic incorrectly settle pending sends.** `src/gui/worker.rs:1310–1324`, `src/send_queue.rs:84–86`  
   `Drop` schedules deletion regardless of whether a network outcome exists. A caught panic or cancelled future can erase the only recovery record. The detached deletion can also race shutdown.  
   **Fix** — Replace unconditional deletion in `Drop` with explicit, awaited settlement after a confirmed outcome or durable failure handoff. Leave interrupted rows pending.

5. **Reconciliation races live sends and account changes.** `src/gui/worker.rs:7026–7051`, `src/outbox.rs:89–115`, `src/gui.rs:8402`  
   Reconciliation scans every row without distinguishing active requests from interrupted ones. A rapid A → B → A switch or same-UIN relogin can classify a still-running send as unknown. Concurrent reconciliation jobs can report the same row twice. A stale GUI event can also be discarded after its row has already been deleted.  
   **Fix** — Serialize reconciliation per account, exclude live requests, validate the activation, and retain unresolved rows until their recovery is acknowledged.

6. **Recovery can permanently discard message text.** `src/outbox.rs:104–115`, `src/gui.rs:4864–4886`  
   Rows are deleted before the GUI accepts them. An existing draft, occupied composer, or second unresolved message in the same thread prevents restoration. A database error midway through reconciliation also loses previously deleted rows. I reproduced the latter with an in-memory SQLite trigger.  
   **Fix** — Keep unresolved entries durably accessible until individually acknowledged. Use transactional reconciliation and preserve existing drafts.

7. **The account check expires before actual transmission.** `src/gui/worker.rs:6881–6912`, `6980–6984`, `7011`  
   A switch can occur during the new database wait or preview fetch. The job then sends using its old session clone. Same-UIN credential replacement can also let an old error expire a newer session.  
   **Fix** — Capture the session generation and revalidate it, the account stamp, and switch state immediately before transmission. Use the existing `expire_if_current_gen` protection at `src/gui/worker.rs:1606`.

8. **Link sends can still automatically resend an ambiguous request.** `src/chat.rs:4871–4889`, `src/gui/worker.rs:6911`  
   The existing link sender falls back to a text POST after every error, including timeouts where the server may already have accepted the link. This pre-existing behavior conflicts with E5's never-auto-resend requirement.  
   **Fix** — Suppress fallback for ambiguous outcomes and return `DeliveryUnknown`. Preserve the existing wire payloads.

## Should-fix

9. **Reconciliation accepts unrelated messages as confirmation.** `src/outbox.rs:105–110`  
   The lookup checks only `cli_msg_id`. Client IDs are millisecond-based, and incoming or different-thread messages can share them. I reproduced both false matches in memory. The query also performs a full messages-table scan.  
   **Fix** — Require matching canonical `thread_id`, `is_outgoing = 1`, and nonempty matching `cli_msg_id`, using the existing composite index.

10. **Schema initialization introduces GUI-thread write contention.** `src/outbox.rs:41–45`, `src/store.rs:679,732`, `src/gui.rs:4780,5383,5391`  
    Every `MessageStore::open` now writes the schema version, even when already current. Existing synchronous GUI reads can consequently wait for SQLite's five-second busy timeout.  
    **Fix** — Return immediately for the current version. Write version metadata only during a transactional migration.

11. **Outbox operations bypass local-data deletion safeguards.** `src/gui/worker.rs:1296–1299,1317–1319,4198–4269`, `src/store.rs:3303–3314`  
    Independent blocking tasks bypass the store-writer flush and history wipe gate. A late operation can recreate a wiped database. Conversation deletion also leaves outbox text behind for subsequent restoration.  
    **Fix** — Coordinate outbox operations with the existing wipe generation and gate. Include applicable outbox rows in conversation deletion.

12. **Compose metadata can survive a stale activation.** `src/chat.rs:4639–4664`, `src/gui/worker.rs:8171–8177`  
    A preview completing after logout can populate the process-global cache and be reused after same-UIN relogin. The cache also receives history-enrichment requests from `src/gui/messages.rs:3122`.  
    **Fix** — Validate activation after fetching, invalidate stale entries on logout or credential replacement, and distinguish composer requests from history enrichment.

13. **Message bodies are exposed through derived `Debug`.** `src/outbox.rs:73–79`  
    Formatting `Unresolved` reveals complete outgoing text, potentially including private URLs or credentials. I found no new direct secret logging in the added log statements.  
    **Fix** — Remove `Debug` or implement a redacted formatter. Add a regression assertion that sensitive text is absent.

14. **Tests miss the critical lifecycle cases.** `tests/send_queue_regressions.rs:74–145`  
    The reopening test reuses the same connection. Source-string assertions cannot establish cancellation safety, startup recovery, stale-account handling, or absence of duplicate network attempts.  
    **Fix** — Add behavioral tests using fake send futures, paused Tokio time, and in-memory SQLite backup/restore. Cover all blockers above, concurrent reconciliation, write failures, client-ID collisions, and the three-second preview timeout.

## Nit

15. **The parser documentation now describes the cache static.** `src/chat.rs:4635–4640`  
    Move the original parser documentation back immediately above `parse_link_metadata`.

## Verification

Reviewed the tracked diff and all three untracked files against `fe8205d`, section 3 of the plan, and the E5 design note. All 14 repository invariants and `git diff --check` passed. SQLite probes confirmed the lookup, partial-deletion, and same-version write issues. Cargo tests and Clippy were not run because this was a strict read-only review. No files were modified.

VERDICT: FAIL
