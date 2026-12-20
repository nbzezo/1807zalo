## Blockers

1. **Rules can cross account boundaries during a switch.** `src/api_mcp.rs:54–60,1194–1233,1473–1491`, `src/gui/modals.rs:7036–7047`  
   An MCP `add` can load A’s rules, switch accounts, then overwrite B’s rules with A’s list. REST export can similarly combine A’s history with B’s rules.  
   **Fix:** Capture one validated account stamp per operation, pass its UIN explicitly throughout, and reject stale or signed-out mutations. Reserve the legacy file for migration.

2. **Migration can overwrite existing account rules and reactivate unwanted replies.** `src/auto_reply.rs:113–136`  
   `read_rules()` treats malformed JSON, permission errors and missing files identically. A damaged account file therefore triggers legacy fallback and replacement. Concurrent first-time migration can also overwrite a newer explicit save.  
   **Fix:** Migrate exclusively on `NotFound`. Fail closed on other errors, use atomic create-if-absent migration, and reload the winning file when another writer wins.

3. **Replies containing URLs change wire content.** `src/gui/worker.rs:1292–1298,6839–6853`, `src/chat.rs:4699–4700,4773–4795,4812–4831`  
   Previously, auto-replies always used the text endpoints. The new command automatically fetches metadata and sends a link card, potentially contacting the embedded URL. This violates the explicit wire-content constraint.  
   **Fix:** Carry a plain-text-only option through `WorkerCmd::SendMessage` and E5. Skip link detection and metadata fetching for auto-replies.

4. **Stale batches can produce replies after same-UIN relogin.** `src/gui/worker.rs:3517–3520,5613–5636,6829–6835`, `src/account_manager.rs:158–165`  
   The poll generation is checked before asynchronous name resolution, but the hook and queued command retain only `AccountStamp`. A same-UIN login can replace the poll generation without changing that stamp. An old batch can consequently send through the new session.  
   **Fix:** Carry the captured poll generation through the hook and queued send. Revalidate it before modifying gate state and immediately before dispatch. Discard superseded work without generating a manual-send failure.

5. **Deduplication does not consistently use server message identity.** `src/gui/worker.rs:1282`, `src/chat.rs:10215–10231,1433–1445`  
   `m.id` can contain `cliMsgId` when `globalMsgId` is available. A socket message with `globalMsgId=S, cliMsgId=C` and its HTTP copy with `msgId=S` receive different gate keys. After cooldown, the same message can receive another reply. Distinct server messages sharing a client ID can also suppress one another.  
   **Fix:** Reuse the existing server-identity resolver and define a conservative fallback for missing server IDs. Test both payload shapes through the actual parser.

## Should-fix

6. **The bounded cache permits replay and stale history.** `src/auto_reply.rs:58–70,98–102`  
   Once 4,096 newer IDs evict an answered message, replaying it after cooldown produces another reply. Even rejected historical messages consume cache entries. The process-wide `armed_at` also survives logout and account reactivation.  
   **Fix:** Separate activation history boundaries from deduplication, reject history before inserting IDs, and retain an appropriate replay watermark or durable answered-ID record. Preserve deduplication across relogin.

7. **Incoming timestamps are not normalized.** `src/gui/worker.rs:1283`, `src/chat.rs:10288–10299`, `src/clock.rs:4–11`  
   The parser preserves raw timestamps. A fresh message expressed in seconds is compared against milliseconds and rejected as history.  
   **Fix:** Use `crate::clock::normalize_ts_ms(m.ts)` and test seconds, milliseconds, missing timestamps and the grace boundary.

8. **GUI rendering can perform synchronous migration and disk flushing.** `src/gui/modals.rs:6413,7035–7048`, `src/auto_reply.rs:121–148`, `src/data_dir.rs:471`  
   Rendering the settings card now potentially creates directories, writes a private file and calls `sync_all()`. The socket handler also performs synchronous file reads, and the gate mutex remains held during file logging.  
   **Fix:** Load and migrate rules off the GUI thread. Cache an account-scoped snapshot, refresh it after changes, and release the gate lock before logging or queueing.

9. **Failed automatic sends can populate manual drafts.** `src/gui/worker.rs:1292–1298,1371–1373,6937–6947`, `src/gui.rs:8415–8417,4864–4885`  
   Auto-replies have no local echo. A network failure or cancelled send therefore reaches `restore_unsent_text()`, potentially inserting automatic reply text into the composer or a saved draft.  
   **Fix:** Preserve automatic-send provenance through failure handling and suppress manual draft restoration for these commands.

10. **Bound MCP clients can still read account-wide rules.** `src/api_mcp.rs:338–340,1180–1189`  
    The existing bound-tool restriction is bypassed through `resources/read` with `zalo://autoreply`. This exposes keywords and reply contents across conversations.  
    **Fix:** Apply the same bound-session restriction to resource access and omit that resource from bound listings.

11. **Regression coverage misses the critical integration cases.** `tests/auto_reply_regressions.rs:53–69,97–131`  
    The bot test covers only 58 seconds of one-sided traffic. The storage test checks paths without performing migration. The worker test searches source strings, so it cannot detect the races or changed send behavior above.  
    **Fix:** Add deterministic offline tests for concurrent migration/save, malformed account files, account changes during operations, same-UIN generation replacement, cancelled sends, mixed wire identities, URL preservation, cache eviction and two interacting bots beyond cooldown. Use isolated temporary rule files and in-memory SQLite where needed.

## Nit

12. **`Debug` exposes incoming message contents.** `src/auto_reply.rs:25–30`  
    The derived implementation prints the complete incoming text and message ID. I found no current logging call formatting this struct, and the new explicit log messages contain no secrets.  
    **Fix:** Remove `Debug` or implement a redacted formatter.

## Verification

Reviewed the complete uncommitted diff and both untracked files against `fe8205d`, the main repository’s section 3 plan and the E6 design note. All 14 repository invariants and `git diff --check` passed. No new `#[allow]`, prohibited GUI unwraps, or cipher changes were found.

The review was strictly read-only. Cargo tests, Clippy and live Zalo execution were not run. E5 integration was assessed through the current `WorkerCmd::SendMessage` path.

VERDICT: FAIL
