| Round-1 S item | Result |
|---|---|
| **#1 — Bound banner height** | **Fixed.** Explicit 30 px allocation, clipped child layout, and truncated text. Headless layout tests pass. |
| **#2 — Repaint at thresholds** | **Fixed.** Both hidden and visible banners schedule their next threshold through `request_repaint_after`. |
| **#3 — Retry affects only the current wait** | **Not fixed completely.** Notifications are no longer stored, but stale tickets can still shorten another wait; see blocker below. |
| **#4 — Carry link generation** | **Fixed.** Board reads and retry validation check the live generation; replacement links publish their initial snapshot. |
| **#5 — Reject late HTTP snapshot writes** | **Fixed.** Conditional updates require the matching identity, generation, and outstanding rejection token. |
| **#7 — Use TextRole::Label** | **Fixed.** Both banner text and retry button use `Label`. |

**Blocker — Retry tickets still do not uniquely identify a backoff.**  
Locations: [src/connection_state.rs:340](</C:/X1 Gen7 _ Document/1807zalo-e3/src/connection_state.rs:340>), [src/socket.rs:1514](</C:/X1 Gen7 _ Document/1807zalo-e3/src/socket.rs:1514>), [src/gui/worker.rs:3380](</C:/X1 Gen7 _ Document/1807zalo-e3/src/gui/worker.rs:3380>).

Successful authentication resets `attempt` to zero without changing the link generation. A delayed retry ticket from an earlier outage can therefore match the same attempt number during a later outage and shorten that unrelated wait.

There is also a race between cloning the status for validation and calling `l.retry.request()`: the socket can finish that backoff and enter another one between those operations. The notification then wakes the newer waiter.

**Fix:** Give every backoff a unique wait ID and validate it inside the socket task when consuming the retry. Add controlled regressions for ticket delivery after recovery and for a backoff changing between validation and notification.

No additional should-fix or nit findings.

Verification: all 14 invariants and `git diff --check` passed. Existing prebuilt binaries passed 25 connection-state tests and seven passive retry tests. The active supersession test was skipped because it writes logs. Compilation and Clippy were not rerun under the read-only constraint.

VERDICT: FAIL
