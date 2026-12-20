## Blocker

**1. A failed follow-up write can permanently skip received events.**  
`src/socket.rs:1667–1711`

The driver advances `queue_cursors` before sending `CMD_GET_MSG` or the next queue pull. The new `send!` macro returns immediately on failure or timeout, bypassing delivery of the current `WsEvent` and potentially ACK processing. Reconnection then resumes from the advanced cursor.

Previously, these two writes ignored errors and continued delivering the received payload.

**Fix:** Deliver the received event and process its ACK before executing fallible follow-up writes. Add a duplex regression with `more: 1`, a blocked follow-up write, and verification of both event delivery and the reconnect cursor.

**2. Superseding an already registered socket leaves its outbound slot usable.**  
`src/socket.rs:539–553,599–616,626–669,1496–1503`

`reserve_active_owner()` changes the owner token without invalidating the existing sender or clearing `WS_ACTIVE_AUTHED`. Until the old driver exits or the replacement registers, `is_connected()` can report the previous account as connected and outbound commands can enter its queue. An older registered handle can also authenticate after reservation.

**Fix:** Revoke the previous slot and readiness atomically when reserving a new owner. Ensure superseded drivers cannot authenticate or flush pending outbound frames. Test replacement of an already authenticated owner while the new handshake remains pending.

## Should-fix

**3. Cooldown identity omits the poll generation required by Bản 2.**  
`src/ws_supervisor.rs:21–25,51–55,84–94`  
`src/gui/worker.rs:3263–3281`

A fresh generation with the same UIN, epoch and cookie inherits the previous rejection cooldown, potentially waiting five minutes. The `running_current` argument only protects the running-link decision.

Include generation identity in cooldown matching and strike accumulation. Test generation replacement during an active cooldown.

**4. A stale generation can dispatch events after relogin.**  
`src/gui/worker.rs:3287–3314`

The generation is checked before awaiting `recv()`. Afterward, `session_matches_activation()` checks only UIN and epoch against the old snapshot. A same-UIN generation replacement during that wait can allow an obsolete event through to control handlers.

Recheck `POLL_STATE.is_current(&l.gen)` immediately after receiving and before dispatch.

**5. Transport diagnostics remain exposed through `Debug` and tracing.**  
`src/socket.rs:356–362,1381`  
`tests/ws_stall_regressions.rs:312–315`

Derived `Debug` prints the complete `Transport(String)`, and the reconnect loop explicitly traces `{exit:?}`. The existing regression demonstrates a credential-bearing diagnostic but checks only `Display`.

Implement redacted `Debug` or use a guaranteed-safe trace representation. Test both formatting paths. I found no confirmed credential leak through the current production connector’s normal error variants.

## Nit

**6. The reconnect regression can hang indefinitely.**  
`tests/ws_stall_regressions.rs:385–386`

The event-draining loop has no outer timeout. A regression that retries `AuthRejected` forever could hang CI despite paused time. Bound the complete scenario with a virtual-time timeout.

## Verification

Reviewed the working tree against `dce2c83` and Bản 2. `git diff --check` passed. I relied on your supplied build, test and mutation results without rerunning them.

The fixed handshake deadline, bounded writes, endpoint rotation, generation-checked expiry, asynchronous HTTP confirmation and background expiry filtering otherwise look sound. No newly introduced wire-content changes found.

**VERDICT: FAIL** — blockers 1 and 2.
