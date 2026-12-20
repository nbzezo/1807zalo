Task E9 (W6): CI for pull requests. Branch ci/windows-pr-job from fe8205d, uncommitted.
Change: .github/workflows/ci.yml gains a `windows` job (windows-latest), parallel to the existing Linux job. Steps: invariants, `cargo clippy --locked --all-targets -- -D warnings` (main is clippy-clean, so this blocks only new warnings), `cargo test --locked`. The YAML parses.
Test: tests/ci_workflow_regressions.rs, red first (missing job). After review it checks both jobs exist and neither has `needs`, `if` or `continue-on-error`, with job slices bounded to the next job (2 tests).
Codex read-only review: VERDICT PASS. Should-fix (the test missed disabled gates) and nit (slice to end of file) are both fixed.
Checks in an isolated worktree: invariants 0; clippy clean; cargo test 1303 passed, 0 failed. After the test fix: 2/2 and clippy clean.
Limitation: the GitHub run itself cannot be verified without a push, which is not allowed. Owner rule: commit locally after Codex and jev; no push.
