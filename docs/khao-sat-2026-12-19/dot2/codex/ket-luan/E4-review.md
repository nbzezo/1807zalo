## Blockers

1. **Existing files can be overwritten or deleted.** `src/gui/worker.rs:10542–10552`, `src/download.rs:151–159`

   Only the final filename is reserved atomically. `File::create` truncates an existing `.part` file, and `discard()` can delete it even when creation failed. Downloading `report.pdf` can destroy an existing `report.pdf.part`, including another download's destination.

   **Fix:** Reserve both paths with `create_new(true)`, retry filename collisions, and clean up only files owned by this transfer.

2. **Downloads cross account boundaries.** `src/gui/workspace.rs:5585,8781`, `src/gui/worker.rs:9587–9619`, `src/gui.rs:9311–9336`

   A download requested by account A can acquire the session lock after account B replaces the session at `worker.rs:4066`, using B's cookies and proxy. Existing transfers also survive logout and account switching. Their filenames, progress, cancellation controls and completion paths remain visible to the next account.

   **Fix:** Capture `AccountStamp` at both dispatch sites, validate it under the session lock, stamp every download event, and cancel previous transfers when replacing the session. Include a session-generation token because same-UIN relogin can preserve the account epoch (`account_manager.rs:158–165`).

3. **Header waits are unbounded and uncancellable.** `src/gui/worker.rs:10528–10532,10590–10594`, `src/session.rs:1533–1539`

   A server can accept the connection and never return response headers. Both initial and resume requests then wait indefinitely. Neither the 10-second connect timeout nor `pump()`'s 30-second idle timeout covers this state. Clicking **Hủy** has no effect.

   **Fix:** Apply the 30-second idle bound to both header waits and select against cancellation. Make session-lock acquisition cancellable too. Recheck cancellation before retries and final publication.

4. **Range resume can silently publish corrupted or incomplete files.** `src/download.rs:134–147`, `src/gui/worker.rs:10579–10616`

   `resume_accepted()` checks only the starting number. It accepts malformed `bytes 300` and a short `bytes 300-399/1000`. In the latter case, EOF publishes a 400-byte file as a successful 1,000-byte download. A changed resource with the same offset can also produce a file containing two different versions.

   **Fix:** Parse the complete `Content-Range`, validate its bounds, total and actual received length, and verify completeness before publication. Require a stable representation validator such as a strong ETag with `If-Range`, otherwise decline unsafe resume.

## Should-fix

5. **Task cancellation bypasses cleanup.** `src/gui/worker.rs:9592–9615,10542–10625`

   Cleanup and registry removal run only on normal completion. Dropping or aborting the future after reservation can leave both files and a stale `DOWNLOADS` entry. The previous writer handled producer disappearance at `worker.rs:10424–10428`.

   **Fix:** Introduce ownership guards for registration and temporary files, disarming them only after successful publication. Ensure cleanup also handles cancellation during `spawn_blocking` reservation.

6. **Resume ignores disk failures.** `src/gui/worker.rs:10581–10582`

   A failed flush is discarded, and failed metadata lookup falls back to the previous offset. On a later retry, that offset can differ from the actual file cursor, causing duplicate bytes.

   **Fix:** Treat both failures as terminal disk errors. Resume only from a verified, successfully flushed offset.

7. **Transport errors can expose signed URLs.** `src/gui/worker.rs:10532`, `src/download.rs:27–35,97`

   Raw request errors can include the complete URL and query credentials. The existing error path displays them in the toast and status text. The new `DownloadError` also derives `Debug` over unrestricted error strings. The new resume log itself contains only byte counts and attempt numbers.

   **Fix:** Strip request URLs with `without_url()` and sanitize errors before storing them. Use safe error categories or redacted `Debug` output.

8. **Progress notices can consume the chat area.** `src/gui/workspace.rs:6281–6296`, `src/gui/controls.rs:450–459`

   The notice uses a vertically centered horizontal layout with unrestricted available height. Multiple downloads can push chat content and cancellation controls outside the clipped panel.

   **Fix:** Give each notice a bounded row height, use stable download-specific widget IDs, and provide a height-limited scrollable area for concurrent transfers.

9. **Tests bypass the production download lifecycle.** `tests/download_regressions.rs:76–146,166–202`

   Tests explicitly call `discard()` themselves, manually invoke `pump()` twice for resume, and check worker wiring through source substrings. They would pass with several of the blockers above.

   **Fix:** Exercise the actual transfer coordinator with injectable in-memory responses and paused time. Cover stalled headers, cancellation during retry and finalization, task abort, `.part` collisions, account switching, same-UIN relogin, malformed and shortened ranges, changed validators, disk failures, and retry exhaustion.

## Nit

10. **Redundant repaint requests.** `src/gui/worker.rs:10491–10500,9615`

    `GuiTx::send()` already requests repaint at `src/gui.rs:2624–2628`. Remove the reporter's extra context field and redundant repaint calls.

## Verification

Reviewed the complete tracked diff and both untracked files against `fe8205d`, the main-repository plan and E4 design note. All 14 repository invariants and `git diff --check` passed. No new GUI-thread blocking I/O, lint suppressions, or cipher-flow changes were found.

Cargo tests and builds were not run to preserve strict read-only operation.

VERDICT: FAIL
