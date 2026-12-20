Task E4 (round 2 of a native Rust Zalo client): resilient file downloads. Branch feat/resilient-file-download from fe8205d, uncommitted.
Change: src/download.rs has a transfer coordinator behind a Fetch trait:
- 30 s idle bound and a cancellable header wait;
- up to 3 resumes, only with a strong ETag plus If-Range and strict Content-Range checks;
- the final file and its .part are reserved with create_new, and only this transfer's own files are cleaned up (guards also run on abort);
- disk errors are terminal; errors carry no URL;
- downloads are bound to the account stamp and generation, and all are cancelled on switch, logout and add-account;
- the GUI shows progress notices with a "Hủy" button in a bounded scroll area, one fixed-height row per download (the last review should-fix, fixed by the coordinator with an anchor test).
Process: half-page design reviewed by Codex. tests/download_regressions.rs has 25 tests with a scripted fake server on paused time, red first (compile error). Codex review round 1 FAIL (8 items, all fixed). Round 2 (gpt-6.1-sol): VERDICT PASS, with one should-fix (notice height), now fixed.
Checks in an isolated worktree: invariants 0; clippy clean; cargo test 1325 passed, 1 failed. The failure is the timing-flaky location_map test, a debug-build 500 ms limit untouched by this branch, which fails on loaded machines. After the last fix: download tests 25/25 and clippy clean.
Owner rule: commit locally after Codex PASS and jev approval; no push.
