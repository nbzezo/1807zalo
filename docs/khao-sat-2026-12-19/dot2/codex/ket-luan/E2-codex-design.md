# E2 design review

**The design addresses the right failure modes, but three correctness issues need fixing before implementation.** The proposed test infrastructure is feasible with the existing dependencies.

Reviewed `fix/ws-stall-detection` at `dce2c83`, identical to `main`, against `AGENTS.md` and `KE_HOACH_THUC_HIEN.md:631–639`. I also inspected the untracked draft `tests/ws_stall_regressions.rs`. This was a read-only review. No tests were executed.

## Findings by severity

### HIGH — Must fix

**1. The stall watchdog cannot interrupt a blocked WebSocket write.**

`src/socket.rs:1193–1211,1230–1232,1284–1297,1328–1353`

The existing `select!` branches await `ws.send()` internally. Once a branch wins, the other branches are no longer polled until that write finishes.

If the TCP send buffer fills, a ping, outbound message, Pong, or queue pull can block indefinitely. The proposed watchdog and `tx.closed()` cancellation will both stop running. Meanwhile, `is_connected()` remains true, suppressing HTTP fallback at `src/gui/worker.rs:2668`.

**Fix:** Bound every awaited write by the current absolute link deadline, including pre-authentication Pong responses. On timeout, terminate the connection and drop its active handle. Bound the best-effort Close separately.

**2. A stale connection can replace the new account’s active outbound socket.**

`src/socket.rs:433–447,1164–1199`  
`src/gui/worker.rs:3160–3186`

The current connection attempt does not observe `tx.closed()` during `connect_async`. Adding a 15-second timeout leaves this race:

1. Account A starts connecting.
2. The user switches to B and drops A’s receiver.
3. B connects and registers its active sender.
4. A’s delayed handshake completes and overwrites B’s global sender.
5. A observes its closed receiver and clears the global slot.

B may remain connected without an outbound sender or authenticated readiness.

`ActiveWsConnectionHandle::drop` protects against an older registered handle clearing a newer one. It cannot prevent a stale attempt registering later.

**Fix:** Race connection establishment against receiver cancellation. Give active socket owners a generation reserved at spawn time and reject stale registrations atomically. Preserve connection-specific ACK cleanup.

**3. `AccountStamp` alone does not protect newly installed credentials for the same account.**

`src/account_manager.rs:158–165,196–205`  
`src/gui/worker.rs:1181–1184,1432–1451,3160–3177,8642–8661`

The account epoch increments only when the UIN changes. A successful login can replace credentials for the same UIN without changing that epoch.

An HTTP confirmation started using old credentials can therefore return `Expired` after fresh credentials have been installed. The existing `expire_if_current` checks UIN and activation, so it can expire the fresh session.

There is a second issue with A → B → A transitions. The socket reuse condition compares only the UIN and cookie, while `ws_gen` is sampled again before every receive. An old socket can be attributed to a newer activation.

**Fix:** Capture the session snapshot, `active_stamp()` and `POLL_STATE.current()` together under the session lock, following `worker.rs:3398–3405`. Bind the socket to that identity for its entire lifetime. Check the captured generation again **inside the expiry lock**, before modifying credentials or saved snapshots.

### MEDIUM — Should fix

**4. HTTP confirmation and the 30-second cooldown can delay account B.**

`src/gui/worker.rs:3159–3183,3371–3385`  
`src/session.rs:738–739,1079–1108`

The GUI socket supervisor is a single sequential task. Awaiting A’s HTTP confirmation and then sleeping for 30 seconds prevents it from noticing that B has become active. The HTTP client itself has a 35-second request timeout.

**Fix:** Make confirmation and cooldown cancellable on account or session-generation changes. Associate the cooldown with the rejected activation. Preserve the existing QR-login and relogin guards at `worker.rs:3679–3687,4919–4938`.

**5. The proposed authentication policy can still retry rejected credentials forever.**

`src/socket.rs:1090–1094,1127–1132`  
`src/background_accounts.rs:123–141,183–206`  
`src/session.rs:1055–1065,1302–1322`

Stopping the inner reconnect loop does not stop the outer supervisors. The GUI will retry indefinitely on repeated `Unreachable` verdicts. Background listeners will retry every approximately 30–33 seconds, including snapshots already marked expired.

The background loader checks login and cookie presence without checking `is_expired_marked()`.

Respawning also resets `endpoint_idx` and discards the task-owned queue cursors, potentially replaying older events.

**Fix:** Explicitly define the recovery policy for each HTTP verdict. Suppress background connections for marked-expired snapshots until credentials change. Preserve cursor continuity where feasible when retrying an unconfirmed rejection.

**6. The 45-second silence threshold assumes server behavior that the cited evidence does not establish.**

`src/socket.rs:15,155–156,339–350,685,1200–1206`

The module comment establishes that `_onPong` matches an `eventId`. It does not establish that every idle connection receives a response within 45 seconds.

The existing ping is an application-level binary command. WebSocket protocol Pong behavior cannot establish its reliability.

An otherwise healthy silent connection would reconnect every 45 seconds. Because authenticated duration exceeds the existing 10-second healthy threshold, backoff would repeatedly reset to its minimum.

**Fix:** Keep 45 seconds as the documented E2 starting threshold. Record sanitized receive-age and reconnect-reason diagnostics. Verify idle behavior against available captures before treating the threshold as proven. Define how simultaneous deadline and receive readiness are resolved.

**7. Authentication classification must use the decoded inner response.**

`src/socket.rs:1252–1276,957–959,1234–1242`  
`src/session.rs:760–761,823–834`

The existing code checks the decrypted AUTHEN body’s `error_code`. The envelope’s code is currently diagnostic information.

Missing, malformed or nonnumeric inner codes must remain retryable failures. They must never default to successful authentication or confirmed expiry.

Also, `3002 NOT_FOUND_WORKER` can arrive as a WebSocket Close after an invalid queue pull. Testing only AUTHEN with code 3002 misses that path.

**Fix:** Preserve the existing decoding order and endpoint rotation for both transport failures and Close frames. Keep the T6 redaction guarantees for every `SocketExit` variant.

**8. Another consumer is affected — the TUI.**

`src/tui.rs:3045–3057,3078–3081`

The TUI calls `socket::spawn` once. A terminal authentication rejection permanently ends its WebSocket task. HTTP fallback continues, but the TUI receives no authentication-specific explanation.

The other direct callers are:

| Consumer | Location |
|---|---|
| GUI | `src/gui/worker.rs:3174` |
| Background listener | `src/background_accounts.rs:205` |
| Call probe | `src/bin/call_probe.rs:380,591,660` |
| Sync probe | `src/bin/sync_probe.rs:24` |
| TUI | `src/tui.rs:3050` |

Update the documented reconnect contract at `src/socket.rs:1065–1068` and explicitly decide how the TUI reports terminal rejection.

### LOW — Implementation and regression risks

**9. `watch` provides the latest state, without guaranteed delivery of every transition.**

`src/socket.rs:1087–1135`

Publish `AuthRejected` before dropping the event sender. Read the retained final value when the event channel closes. Ensure that dropping the status receiver in the compatibility wrappers does not terminate the socket task.

A test expecting every intermediate watch value can be flaky because updates may coalesce.

**10. Existing source-based regression tests depend on the current worker structure.**

`tests/account_bound_commands_regressions.rs:235–239`  
`tests/account_bound_calls_regressions.rs:91`  
`tests/generation_cell_regressions.rs:176–183`

Extracting the shared expiry helper or replacing `ws_gen` with a stored stamp can break these assertions. Update them alongside the implementation, preserving their account-isolation guarantees.

## Concrete recommended changes

### Connection lifecycle

- Use one absolute `tokio::time::Instant` deadline from connection establishment through successful AUTHEN decoding.
- Use Tokio instants consistently for `last_rx` and authenticated duration. The existing `std::time::Instant` at `socket.rs:1096,1278` will not advance with paused Tokio time.
- Bound every write and observe receiver cancellation during connection establishment.
- Preserve the active/passive distinction, global sender ownership, ACK cleanup, queue cursors and endpoint rotation.
- Keep jitter independent of exponential backoff calculation. Handle non-finite input and randomness failure without panicking.

### Authentication policy

Keep HTTP confirmation. It is useful because the repository establishes the HTTP meaning of `600` and `-102`, while the same interpretation for WebSocket AUTHEN deserves independent evidence.

| Result | Recommended action |
|---|---|
| AUTHEN success | Mark authenticated and publish `Online` |
| AUTHEN 600 or -102 | Stop the current socket loop and confirm the captured session |
| HTTP `Expired` | Revalidate stamp and session generation, then use the guarded expiry path |
| HTTP `Valid` | Retry with bounded, account-specific cooldown |
| HTTP `Unreachable` | Preserve credentials and retry with bounded backoff |
| Other AUTHEN errors or Close 3002 | Rotate endpoint and reconnect |
| Stale activation or generation | Discard the result immediately |

### Wire compatibility

The proposed timeout and jitter logic can preserve existing application-frame content. Keep the current URL construction, headers, binary ping encoding, `eventId`, AUTHEN decoding, queue selection, cursor handling and request sequencing.

Two observable changes should be documented:

- An explicit Close on stall adds a WebSocket control frame.
- HTTP confirmation adds a profile request following authentication rejection.

Do not introduce protocol-level Ping frames or change cipher/signing behavior to implement E2.

## Test feasibility and gaps

**The proposed test stack is supported without Cargo changes.** I verified the manifest, lockfile and locally cached dependency sources.

| Requirement | Existing support |
|---|---|
| `tokio::io::duplex` | Tokio 1.54.0, `io-util`, `Cargo.toml:29` |
| Paused clock | `test-util`, `Cargo.toml:104` |
| Async test macros | `macros`, `Cargo.toml:29` |
| `accept_async` and `client_async` | tokio-tungstenite 0.24.0, `handshake`, `Cargo.toml:30` |
| WebSocket sink and stream | futures-util, `Cargo.toml:31` |
| Jitter randomness | getrandom 0.3.4, `Cargo.toml:55` |

Use `#[tokio::test(start_paused = true)]` with the default current-thread runtime. The draft’s concurrent in-memory handshake and plaintext AUTHEN fixture at `tests/ws_stall_regressions.rs:24–38` are appropriate.

The draft currently exercises `SocketRole::Passive`. It needs these additional regressions before approval:

| Priority | Missing regression |
|---|---|
| P0 | Small duplex buffer, peer stops reading, blocked write still terminates by deadline |
| P0 | A connects late after B registers and cannot replace B |
| P0 | Old HTTP expiry result arrives after same-UIN credential replacement |
| P0 | A → B → A with identical credentials rejects stale events and expiry |
| P0 | Switch during HTTP confirmation or cooldown starts B promptly |
| P1 | Connection consumes 14 seconds, leaving only one second for AUTHEN |
| P1 | Continuous pre-authentication traffic cannot extend the handshake deadline |
| P1 | Active stall clears readiness and fails only that connection’s ACK waiters |
| P1 | Final watch status is observable after event-channel closure |
| P1 | Close 3002 rotates endpoints and preserves queue cursors |
| P1 | Missing or malformed AUTHEN codes never expire credentials |
| P1 | Marked-expired background snapshots do not reconnect |

Test the outer reconnect supervisor with an injected connector and the worker’s authentication decisions with an injected HTTP verdict. Keep all tests offline under `tests/`, without accessing real session files.

## VERDICT: FAIL

The overall architecture is viable, including the combined handshake deadline, HTTP confirmation and in-memory testing approach. Resolve the blocked-write watchdog, stale active-socket registration and session-generation expiry races before implementation approval.
