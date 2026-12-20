## Blocker

1. **Empty or unsafe account IDs still write to shared storage** — `src/gui/worker.rs:7653–7661`, `9916–9918`, `src/storage_manager.rs:267–273`, `302–308`.

   Both storage helpers fall back to `shared` for invalid UINs. This violates the design’s explicit requirement to skip disk writes for invalid scopes. The signed-out account picker can actually request avatars with an empty scope (`src/gui/modals.rs:11201`).

   **Fix:** Validate `scope.account_id` with `is_safe_uin` before resolving cache paths. Skip disk caching for invalid owners while preserving image decoding and GUI delivery. Add empty and unsafe UIN regression tests.

## Should-fix

2. **Sticker searches can still acquire B’s session for A’s request** — `src/gui/worker.rs:8007–8019`, `8048–8062`.

   Both commands capture the shared session handle and clone the session inside the spawned task. A switch before that clone assigns B’s identity to A’s search, including its thumbnail prefetch and cached results. Composer results can contain A’s typed phrase (`src/chat.rs:5605–5611`).

   **Fix:** Carry the originating GUI account through both commands and verify the captured session belongs to it before performing the search. Ensure stale requests release their loading state.

3. **Background clipboard and screenshot writes still follow the active account** — `src/gui/worker.rs:8267`, `10742`, `src/gui/messages.rs:726`.

   Despite the design’s assumption that this helper runs on the GUI thread, both background paths call it. A screenshot started under A can finish after switching to B and leave its PNG in B’s cache. The stale-result filter subsequently discards the GUI event, leaving the file behind.

   **Fix:** Pass the existing `account` or `origin.uin` through the clipboard helpers and resolve the directory explicitly.

4. **Legacy avatar lookup can read another account’s cache** — `src/gui/theme.rs:1150–1159`.

   During the interval when the worker has activated B but the GUI still displays A, the legacy lookup uses B’s directory while the command carries A’s scope. It can consequently substitute B’s local avatar path for A’s network URL.

   **Fix:** Capture the scope once and use `media_cache_dir_for(&scope.account_id)` for both legacy and current avatar lookup. Prefer moving the filesystem probes into the worker.

5. **Regression coverage does not exercise the actual race or GUI delivery** — `tests/media_owner_regressions.rs:21–83`.

   The runtime tests cover directory selection and session identity. The remaining checks inspect source text. They would still pass if completion began discarding retired scopes, leaving `loading_stickers` stuck. The video assertion at line 61 is effectively tautological.

   **Fix:** Extract a testable owner-to-path decision and use temporary storage with synthetic image bytes. Cover A→B, A→B→A, same-UIN relogin, invalid owners, HD photos, video thumbnails, and successful or failed completion releasing the loading key. Verify B’s folder remains untouched.

## Nit

6. **Stale documentation** — `src/account_manager.rs:253`, `src/chat.rs:4997`.

   The comments still recommend the active-account helper and describe sticker caching as belonging to the active account.

   **Fix:** Reference `ensure_media_cache_dir_for` and the captured session’s account.

## Verification

The main download paths correctly retain A’s directory across a switch and preserve GUI delivery. I found no new GUI-thread blocking, secret-bearing logs or `Debug` implementations, cancellation mechanism, wire changes, or cipher changes.

`git diff --check` and all 14 repository invariants passed. Cargo builds and tests were not run because this was a strict read-only review. The worktree was unchanged.

VERDICT: FAIL
