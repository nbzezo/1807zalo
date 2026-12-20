Task E3 (round 2 of a native Rust Zalo client): connection-state banner with a "retry now" button. Branch feat/connection-state-banner from fe8205d, uncommitted.
Change:
- src/connection_state.rs is a pure board keyed by account stamp and link generation: the banner appears after 3 s, "interrupted" after 10 s, and the GUI schedules repaints at the next threshold, so it updates without input.
- A single-line banner of fixed height (30 px, elided text, TextRole::Label) with a "Thử lại" button.
- A retry ends only the backoff wait it names (unique monotonic wait id, checked inside the socket task), so stale tickets cannot shorten another wait.
- Late HTTP verdicts apply only through a matching rejection token.
Process: design reviewed by Codex. Tests: connection_state_regressions (25, including headless egui layout and repaint checks) and ws_retry_regressions (10, paused time, in-memory websockets), red first. Mutation check: weakening the wait-id check makes 5 retry tests fail. Codex code review rounds: 1 FAIL (6 items, all fixed); 2 FAIL (one blocker about retry ticket identity, fixed); 3 (gpt-6.1-sol) VERDICT PASS, no findings. Under the owner's new risk policy E3 needs only one code review round.
Checks in an isolated worktree: invariants 0; clippy clean; cargo test 1336 passed, 1 failed. The failure is a timing-only location_map test (500 ms limit in a debug build) that this branch does not touch; it fails on every branch while the machine is loaded.
Owner rule: commit locally after Codex PASS and jev approval, then merge into local main; no push.
