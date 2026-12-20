Task E10 (round 2 of a native Rust Zalo client): QR and password login no longer hold the shared session lock across network calls. Branch fix/login-without-session-lock from fe8205d, uncommitted.
Change:
- Login works on a copy of the session.
- A shared login-attempt counter (src/login_attempt.rs) is bumped by each new attempt, switch, logout and wipe.
- One short guarded section, run only if the attempt is still current, installs the session, saves it, replaces the poll generation, activates the account, records the "installed attempt" marker and sends LoginSuccess.
- The initial poll and the mute/archived syncs use the captured generation.
- Login events carry their attempt. The GUI drops stale progress and failure events, and delivers a success only if that attempt's session is still installed (the marker is cleared under the lock wherever the session is cleared or replaced).
- Missing or non-object login info gives a Vietnamese LoginFailed.
Process: design reviewed by Codex. Tests: login_attempt_regressions (13 behavioural, including barrier-controlled interleavings), login_lock_regressions (7 source checks), updated generation_cell anchors. All red first.
Codex code review took 6 rounds. Rounds 2–5 found deeper interleavings, and an intermediate "retire installed session" mechanism added new bugs, so it was replaced in round 6 by the simpler invariant: "GUI shows success only if that session is still installed". Round 6 (gpt-6.1-sol): VERDICT PASS, no findings.
Deferred as pre-existing by owner decision: Session clones share one cookie jar.
Checks in an isolated worktree: invariants 0; clippy clean; cargo test 1320 passed, 2 failed. Both failures are timing-only location_map tests (500 ms limit in a debug build) that this branch does not touch; they fail on every branch while the machine is loaded.
Owner rule: commit locally after Codex PASS and jev approval, then merge into local main; no push.
