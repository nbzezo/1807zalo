Task E6 (round 2 of a native Rust Zalo client): auto-reply split per account (owner decision), with loop protection. Branch fix/auto-reply-per-account from fe8205d, uncommitted.
Change: src/auto_reply.rs has a ReplyGate:
- 60 s per-thread cooldown and 6 replies per minute;
- 30 s history grace, checked before dedupe;
- dedupe by server message id, so socket and HTTP copies count once;
- timestamps normalized.
Rules are stored per account. The legacy file is migrated only when the account file is missing, using an atomic create-if-absent; a broken file fails closed. Auto-replies use a dedicated plain-text command (no link card), and a failure never restores text into the composer.
Process: design reviewed by Codex. tests/auto_reply_regressions.rs has 17 tests, red first. Codex review round 1 FAIL: in-scope items fixed; pre-existing MCP and GUI-thread IO items deferred by owner decision. Round 2 (gpt-6.1-sol): VERDICT PASS, no findings.
Checks in an isolated worktree: invariants 0; clippy clean; cargo test 1318 passed, 1 failed. The failure is the known timing-flaky location_map test, untouched by this branch.
Behaviour is verified by code and tests only, not on a live account. Owner rule: commit locally after Codex PASS and jev approval; no push.
