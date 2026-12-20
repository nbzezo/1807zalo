## Blockers

**B1 — Account switching still leaves a window for cross-account outbound frames.**  
`src/gui/worker.rs:3277,3286–3290,4027–4038` · `src/socket.rs:609–615,1294`

Reservation now correctly revokes the previous slot. However, reservation happens when the supervisor spawns the replacement socket. The worker can commit account B while the supervisor is still waiting up to 1,500 ms on account A’s receiver.

During that window, `is_connected()` can still report true for A, and B’s Sync V2 request can be sent through A’s authenticated socket (`src/history_sync.rs:1294–1299`).

Revoke the active owner inside the session-generation replacement critical section. Also ensure a supervisor holding an older snapshot cannot subsequently reserve a new owner for it. Add a regression covering the interval between account replacement and supervisor wake-up.

**B2 — A confirmed rejection can race ahead of `AccountSwitched` and leave the GUI inconsistent.**  
`src/gui/worker.rs:1508–1516,4038–4099` · `src/gui.rs:7225–7227,7303–7312`

The worker publishes B’s active identity before awaiting thread hydration. Meanwhile, the independent WS supervisor can connect as B, receive a rejection, confirm it over HTTP, and expire B.

The GUI still displays A, so it discards B’s `SessionExpired`. The subsequent `ReloginAfterExpiry` can clear the active identity before the GUI handles `AccountSwitched`, causing that event to be discarded too. The stale-event branch also skips clearing `SWITCH_IN_PROGRESS`.

Defer WS rejection processing until the GUI has adopted the switched account, then revalidate the identity and generation. Test with deliberately delayed switch hydration and immediate rejection.

## Should-fix

**S1 — A stalled connection remains available for sends during bounded close.**  
`src/socket.rs:1534–1543,566–578`

The active handle remains alive while `ws.close(None)` waits up to two seconds. During that interval, readiness remains true and newly queued outbound frames can be accepted even though the driver will never drain them.

Release the active handle before awaiting close. Test readiness while the close write itself is blocked.

**S2 — A transient successful authentication can fail to reset the rejection cooldown.**  
`src/gui/worker.rs:3484–3499` · `src/socket.rs:1414,1651–1652`

A `watch` receiver retains only the latest value. If authentication succeeds and the connection immediately closes, `Reconnecting` can overwrite `Online` before the supervisor observes it. A subsequent rejection then inherits previous strikes despite successful authentication.

Reset the cooldown when consuming the successful `CMD_AUTHEN` event as well. Test rejection → successful authentication → immediate disconnect → rejection.

**S3 — The generation-sensitive integration paths lack regression coverage.**  
`tests/ws_supervisor_regressions.rs:18–94` · `src/gui/worker.rs:1471–1508,3293–3296`

The pure tests supply generation numbers and `still_current` manually. They cannot detect a missing `GenerationCell` ID increment, omission of the post-receive generation check, or removal of the generation guard in the actual expiry path.

Add tests exercising real generation replacement and delayed verdict/event delivery.

## Nits

**N1 — Several deadline regression tests can still hang under mutation.**  
`tests/ws_stall_regressions.rs:132,152,265`

The reconnect test is now bounded, resolving the original N6. These other tests still await the driver directly. Removing deadline enforcement could leave them running indefinitely. Wrap their joins in an independent virtual-time timeout.

## Round-one verification

| Finding | Result |
|---|---|
| B1 — Event delivery before follow-up writes | Fixed |
| B2 — Reservation revokes existing slot | Fixed at reservation time. See new B1. |
| S3 — Generation in cooldown identity | Fixed |
| S4 — Generation rechecked after receive | Fixed |
| S5 — Transport diagnostic redaction | Fixed |
| N6 — Reconnect test bounded | Fixed |

I found no new credential disclosure or unintended wire-content change. The accepted exclusions remain out of scope.

Read-only review against `dce2c83`. I inspected the working tree, untracked implementation and tests, and connected callers. I relied on your reported test and Clippy results without rerunning them.

**VERDICT: FAIL** — B1 and B2 require correction.
