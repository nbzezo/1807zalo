## Blocker

**B1 — An inactive account can reclaim the active socket during QR cooldown.**  
`src/gui/worker.rs:3275–3296, 4731–4754` · `src/gui.rs:12246`

The supervisor combines the session’s UIN with `active_stamp().epoch` without checking that their UINs match.

Reproduction:

1. Trigger QR rate limiting, then return to saved account A.
2. Choose Add Account again before the cooldown expires.
3. The GUI clears the active UIN. `RequestQr` returns early because of the cooldown, leaving A’s worker session intact.
4. The supervisor sees a new epoch and reserves a fresh active socket for A despite the signed-out UI.

Require a nonempty session UIN matching the captured active stamp before constructing `wanted`. Add a regression covering this mismatch.

## Should-fix

**S1 — Revocation does not terminate an authenticated driver.**  
`src/socket.rs:609–621, 1409–1414, 1584–1587`

Revocation removes the global sender, but the old driver can still drain queued outbound frames, send pings and issue follow-up pulls. A closed `out_rx` simply disables the `Some(frame)` select branch. A superseded connector that keeps failing can also retry until its event receiver is dropped.

Add an owner-cancellation signal covering connect, drive, blocked writes and backoff. Test revocation after authentication while keeping the event receiver alive.

**S2 — The GUI releases the switch guard before finishing identity installation.**  
`src/gui.rs:7312–7334` · `src/gui/worker.rs:1527–1535, 4740`

A deferred rejection can expire B and start QR login after the flag clears but before the GUI calls `set_active_uin(B)`. That call can restore B’s global identity after the worker has cleared it, advancing the epoch again.

Move the flag release past identity installation and update the existing source-level regression accordingly.

## Nit

**N1 — The deferred-verdict timeout log is misleading.**  
`src/gui/worker.rs:1513–1515`

Exhausting the one-minute wait reports that the account changed, even when the same account remains current and the switch is still pending. Log these outcomes separately.

## Verification

The working-tree hashes match the supplied diff. I independently confirmed **zero invariant violations** and a clean `git diff --check`.

The bounded close, cooldown reset, generation checks and bounded driver joins are present. I did not rerun Cargo tests or Clippy under the strict read-only constraint.

**VERDICT: FAIL** — B1 remains an account-isolation blocker.
