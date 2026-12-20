## Blocker

1. **The banner can consume the entire chat panel.** `src/gui/workspace.rs:6290–6293`, `src/gui/controls.rs:451–458`

   `controls::notice` uses a horizontally centered layout with no height constraint. In egui 0.29.1, this can allocate the full remaining panel height, particularly when the retry button is present. The header, messages and composer can be pushed below the clipped viewport.

   **Fix:** Give the notice a bounded initial row height using `allocate_ui_with_layout`, allowing additional height for wrapped text. Add a headless egui regression test comparing banner height in short and tall windows.

2. **The banner can remain invisible throughout authentication cooldown.** `src/gui/worker.rs:1536–1541, 3573–3578, 3605–3606`, `src/connection_state.rs:143–150`

   If authentication fails and HTTP returns `Valid` or `Unreachable` within three seconds, both immediate repaints occur before the visibility threshold. The supervisor subsequently has no link and merely sleeps. The reactive GUI has no guaranteed repaint when the threshold expires. Similarly, the final transition to offline can be missed when the supervisor wakes just after ten seconds.

   **Fix:** Schedule a repaint for the next outstanding threshold using `request_repaint_after`, including during cooldown. Test an idle GUI with a fast HTTP verdict and no subsequent events.

3. **Retry can bypass a future backoff instead of the current one.** `src/socket.rs:1462–1469, 1495–1510`, `src/gui/worker.rs:3357–3366`

   `LinkStatus::Reconnecting` remains published after backoff ends and throughout the next handshake. A click during that handshake passes validation and stores a `Notify` permit. Even if authentication succeeds, the permit survives and skips the next unrelated transport backoff. Repeated clicks can also accelerate multiple attempts.

   **Fix:** Publish `Connecting` when each attempt begins and scope retry notifications to the current backoff, using a fresh per-wait handle or an attempt token. Test clicks during handshake, recovery followed by another disconnect, and repeated clicks.

## Should-fix

4. **Retry commands and banner reads lose the sign-in generation.** `src/connection_state.rs:189–199, 216–226`, `src/gui/workspace.rs:6296–6300`, `src/gui/worker.rs:3333–3343, 3357–3366`

   The board stores a generation, but GUI reads and queued retries validate only UIN and epoch. A same-UIN credential replacement can advance `POLL_STATE` without advancing the account epoch. An old banner can remain visible until the replacement link publishes its first observation, and an old queued click can affect that replacement.

   **Fix:** Carry an opaque link generation with the displayed snapshot and retry command. Validate it against the live generation and link before notifying. Publish the replacement link's initial state immediately. Add a same-UIN, unchanged-epoch regression.

5. **A late HTTP confirmation can overwrite a newer snapshot.** `src/gui/worker.rs:1511–1541, 3594–3600`, `src/connection_state.rs:173–181`

   The detached confirmation task checks identity, releases the session lock, performs synchronous logging, then unconditionally replaces the board entry. A switch or replacement link can publish newer state in between. Additionally, the initial rejection cooldown is 30 seconds while the HTTP client timeout is 35 seconds, so a newer socket can already be online when the old verdict arrives.

   **Fix:** Apply confirmation results conditionally against the specific outstanding rejection, using an identity and rejection sequence token. Reject late results after recovery, replacement or logout. Test delayed confirmation across these transitions.

6. **The regression suite does not exercise the critical supervisor races.** `tests/connection_state_regressions.rs:194–228`, `tests/ws_retry_regressions.rs:36–125`

   The supervisor tests check source substrings. The retry tests use passive sockets and stop after observing the second attempt. They cannot detect stale permits, cancellation racing retry, stale HTTP writes or missed repaint deadlines.

   **Fix:** Add deterministic behavioral tests using paused Tokio time, in-memory sockets and controlled completion channels. Include receiver closure and owner supersession while retry is pending.

## Nit

7. **The banner typography differs from the revised design.** `src/gui/workspace.rs:6292`, `src/gui/controls.rs:57,458`

   The shared notice uses `TextRole::Body` for both text and button. The revised E3 design specifies `TextRole::Label`.

   **Fix:** Provide a compact notice variant using `TextRole::Label`.

## Verification

- Reviewed all four modified files and all three untracked files against `fe8205d`, section 3 of the plan and the revised E3 design.
- `python -B scripts/check_invariants.py` passed all 14 checks. `git diff --check` passed.
- Found no new credential logging, unsafe `Debug` exposure, wire or cipher changes, blocking GUI I/O, or prohibited lint suppressions.
- Cargo tests, compilation and interactive GUI verification were not performed under the strict read-only constraint. The layout finding was verified against the installed egui source.

VERDICT: FAIL
