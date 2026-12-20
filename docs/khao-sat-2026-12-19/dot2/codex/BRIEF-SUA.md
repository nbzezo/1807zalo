# Fix-round brief (shared by every fixing agent)

You fix ONE branch worktree after a read-only Codex review failed it. Work only inside that worktree.

Inputs:
- Codex review: `C:/X1 Gen7 _ Document/1807zalo/docs/khao-sat-2026-12-19/dot2/codex/<TAG>-review.txt`. The final answer follows the last line that is exactly `codex`.
- Triage, which says what to fix: `C:/X1 Gen7 _ Document/1807zalo/docs/khao-sat-2026-12-19/dot2/codex/PHAN-LOAI.md`. Fix every item in the **S** column for your branch. Do NOT fix the **H** items; they are deferred. Owner decisions: a proxy failure blocks the connection and never goes direct; auto-reply rules are per account; E5 #8 IS fixed (an ambiguous link-send failure such as a timeout or transport error must not fall back to a text resend: report DeliveryUnknown; a clear server refusal may still fall back; wire payloads unchanged).
- Design note: `C:/X1 Gen7 _ Document/1807zalo/docs/khao-sat-2026-12-19/dot2/<TAG>-thiet-ke.md`. Update it briefly in Vietnamese ("Bản 2 sau phản biện") with what changed.
- Clippy findings from the isolated check run: `.../dot2/<TAG>-clippy.txt`; fix them too.

Repo rules (AGENTS.md; they override everything):
- Rust comments and logs in English. User-facing strings in Vietnamese.
- Tests go in `tests/`, never `#[cfg(test)]` in src. Use `:memory:` SQLite. No network: no real sockets; use `tokio::io::duplex`, paused time, fakes.
- No new `#[allow]`. No `.unwrap()`/`.expect()` in src (tests may use expect). Do not change wire content or cipher flows.
- `python -B scripts/check_invariants.py` must pass.
  - R6 is a ratchet on `//` line comments in src: do not add any; use `///` doc comments or none.
  - R7: no new `Instant::now()` in src/gui.
  - R13/R14: no raw font sizes or colours in src/gui*.
- Source files use CRLF. Edit with the Edit tool, or with a script that preserves CRLF. Do not convert line endings.
- Never run `git commit`, `git push`, `git stash`, `git checkout` or `git reset`. Leave the change uncommitted.
- Prefer behavioural tests (pure functions, fakes, in-memory streams, paused tokio time) over source-text scans for the new fixes. A test for a fix should fail without the fix; check this once by reasoning or a quick revert of that hunk with Edit.

Build environment (Git Bash):
```
export CMAKE_POLICY_VERSION_MINIMUM=3.5
export CARGO_TARGET_DIR="<worktree>/target"   # your own target dir; never share another one
```
- Run `cargo clippy --locked --all-targets -- -D warnings`.
- Run `cargo test --locked --no-fail-fast --test <each test file you touched or that covers the code you touched>`.
- Run the `tests/` files whose names relate to the code you changed (grep tests/ for the function names).
- Do not run the whole test suite; the coordinator does that.
- Builds are slow (first build 15–25 min): run long cargo commands with a generous timeout or in the background.
- `tests/location_map_integration.rs` has a known timing-flaky test; ignore it.

Report back (concise, English):
1. Each S item: fixed, and how (file:function), or why not.
2. Tests added or changed.
3. The final clippy result and test results.
4. Anything you think the coordinator must decide.
