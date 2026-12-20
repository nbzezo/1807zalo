## Blocker

None found.

## Should-fix

**S1 — Revocation can still lose a race against a ready write.**  
`src/socket.rs:1517–1524, 1591–1609`

Both `select!` calls use Tokio’s default randomized polling order. If revocation and a queued outbound frame are simultaneously ready, the driver can dequeue the frame and complete its write after revocation.

Prioritize cancellation in `send_bounded` with `biased;`. Add a duplex regression that queues outbound data, revokes ownership before the driver resumes, and verifies that the server receives no queued frame.

**S2 — Clearing the GUI identity leaves a short window for the previous socket.**  
`src/gui.rs:12246` · `src/gui/worker.rs:3275–3302, 3541–3543, 4730–4737`

The B1 fix prevents repeated respawning for an inactive account. However, `begin_add_account` clears the active UIN independently of the session lock. If QR cooldown prevents session reset, an existing socket can remain registered until the supervisor observes the change. A reservation based on an immediately preceding stamp read can also complete during this window.

Invalidate ownership when clearing the active identity and coordinate reservation with that identity change. I classify this as nonblocking because the successful account-switch path still revokes ownership under the session lock before publishing the replacement account.

## Nit

**N1 — The handshake regression bypasses the owner watch.**  
`tests/ws_active_slot_regressions.rs:114–141` · `src/socket.rs:1501`

The test uses `drive_connection`, which supplies `owner: None`. It verifies rejection by `mark_authenticated`, but cannot detect removal of owner cancellation during the handshake. Add a `run_link_loop` case with `Some(owner)` that revokes ownership while the server withholds `AUTHEN`.

## Verification

- Working-tree hashes match the supplied diff, including all four untracked Rust files.
- Independently confirmed zero invariant violations and a clean `git diff --check`.
- Confirmed the round-three identity filter, owner watch, switch-release ordering, and distinct rejection logs.
- Cargo tests, Clippy, and mutation results are user-reported. I did not rerun them under the strict read-only constraint.

**VERDICT: PASS**
