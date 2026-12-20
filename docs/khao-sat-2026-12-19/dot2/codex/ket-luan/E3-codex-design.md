# E3 design review

The proposed separation between a pure connection-state model, the WebSocket supervisor, and the GUI is sound. However, the current design has several lifecycle and retry problems that can produce misleading banners or defeat E2’s reconnect safeguards.

## High severity — must fix

### 1. Retry does nothing during ordinary network failures

`src/socket.rs:1394–1414` · `src/ws_supervisor.rs:84–95` · `src/gui/worker.rs:3263–3291`

E2 has two independent retry mechanisms.

- Transport failures use backoff **inside the running socket task**.
- Authentication rejection ends that task and establishes a supervisor cooldown.

When `attempt >= 3`, the socket task is still running. Clearing the supervisor cooldown and waking it leaves `should_spawn()` returning `false`. The button appears functional but accomplishes nothing.

**Fix:** Give the running socket task a one-shot retry signal that interrupts its backoff sleep. Handle supervisor cooldown separately. Ignore retries when already online or connecting. Preserve endpoint rotation, queue cursors and accumulated backoff.

### 2. An unscoped `Notify` can retry the wrong account

`src/account_bind.rs:11–23` · `src/gui/worker.rs:1549–1556,3247–3262,3821–3826` · `src/ws_supervisor.rs:19–37`

Checking `origin` when receiving `ReconnectNow` is insufficient. Account A can pass validation, then the user switches to B before the supervisor consumes the notification. A bare `Notify` carries no identity.

Additionally, `AccountStamp` does not distinguish credential replacement within the same activation.

**Fix:**

- Disable retry while `account_switch_in_flight`.
- Pass a stamped retry request through a bounded channel, or store one alongside `Notify`.
- Revalidate against the live session, active stamp, switch flag, link identity and poll generation when consuming it.
- Coalesce repeated clicks and discard obsolete requests.

Never clear an unrelated cooldown.

### 3. The first connection event for a switched account can be lost

`src/gui/worker.rs:4026–4038,4066–4099` · `src/gui.rs:7295–7334` · `src/account_bind.rs:15–19`

The worker installs B’s session and changes the active epoch before loading its threads and sending `AccountSwitched`.

During that interval, the supervisor can publish B’s `ConnectionChanged`. The GUI still displays A, so `result_applies` correctly rejects it. If B remains in cooldown and the worker only publishes changes, the GUI never receives another usable snapshot during that cooldown.

**Fix:** Retain the latest stamped connection snapshot and replay it after the GUI adopts an activation. Scope deduplication to the link identity and generation, including initial publication on replacement.

Keep `result_applies`. Relaxing that filter would introduce cross-account leakage.

### 4. The proposed expired-session banner is unreachable

`src/gui.rs:7225–7246,10069–10090` · `src/gui/worker.rs:1499–1513`

A valid `SessionExpired` immediately sets `is_logged_in = false`. The next render displays the login screen. `render_chat_workspace` is never called, so its expired-session banner cannot appear, even without the three-second delay.

**Fix:** Display confirmed expiry immediately on the login screen using a dedicated persistent reason. Keep the existing QR recovery flow. Clear that reason on successful login or identity change.

Do not require a future socket `Online` event to release expired state.

### 5. Manual retry can defeat E2’s authentication cooldown

`src/ws_supervisor.rs:14–17,57–76` · `src/gui/worker.rs:1464–1498,3487–3506`

Every rejected socket starts an asynchronous HTTP confirmation. Repeated manual retries can create overlapping confirmations and bypass the intended 30–300 second cooldown. Clearing the cooldown object also loses its strike history.

**Fix:** Permit at most one outstanding confirmation per identity and generation. Disable retry while verification is pending. If manual override is supported afterward, consume it once, retain the strike count and enforce a minimum retry interval.

`Notify` itself does not inherently create a busy loop. Unconditional cooldown bypass and repeated requests create the risk.

## Medium severity — should fix

### 6. The three-attempt threshold does not mean seven seconds

`src/socket.rs:156–158,342–348,446–453,1394–1414`

With immediate failures and fresh backoff, E2 publishes each attempt **before** sleeping.

| Published state | Approximate elapsed time |
|---|---:|
| Reconnecting 1 | 0 s |
| Reconnecting 2 | 0.5–1 s |
| Reconnecting 3 | 1.5–3 s |
| Reconnecting 4 | 3.5–7 s |

Handshake timeouts can add 15 seconds per attempt. A silent authenticated socket already takes 45 seconds to detect.

**Fix:** Keep three seconds as a reasonable initial anti-flicker delay. If offline classification is intended to represent seven seconds of continuous disruption, use elapsed outage duration directly.

### 7. The banner can flicker, appear late or remain hidden indefinitely

`src/gui.rs:2607–2614,10020` · `scripts/check_invariants.py:431–451`

Resetting the stored `Instant` whenever `attempt` changes restarts the visibility delay. Transitioning from `Reconnecting` to `Offline` can also hide an already visible banner.

The GUI is event-driven. Receiving an event wakes it once, which does not guarantee another repaint three seconds later.

**R7 is already at 33/33 manual timers in the current working tree.**

**Fix:** Track one continuous outage start across reconnect attempts, offline transitions and cooldown. Use egui’s `ctx.input(|i| i.time)` and `request_repaint_after(remaining)` for the pending deadline. Reset the outage clock only on recovery or activation replacement.

### 8. Socket disconnection does not establish that messaging is offline

`src/gui/worker.rs:2753–2779,5355–5378`

HTTP polling activates when the WebSocket disconnects. Messages may continue arriving while E3 reports `Offline`. Authentication rejection also does not establish a network outage.

The proposed Vietnamese copy incorrectly promises that messages will arrive only after network recovery.

**Fix:** Describe the observed condition accurately.

- Reconnecting — **“Đang kết nối lại…”**
- Socket unavailable — **“Kết nối thời gian thực bị gián đoạn. Tin nhắn có thể đến chậm.”**
- Authentication verification — **“Đang kiểm tra phiên đăng nhập…”**
- Confirmed expiry — **“Phiên đăng nhập đã hết hạn. Vui lòng đăng nhập lại.”**

### 9. Stamp-based hiding alone leaves stale state in memory

`src/account_reset.rs:58–68` · `src/gui.rs:6038–6072,6624–6648` · `src/account_manager.rs:158–165`

An A → B → A switch is protected by the epoch. However, the reducer must never inherit A’s sticky `SessionExpired`, outage timestamp or retry state when applying B’s first event. Same-UIN credential replacement can also retain the epoch.

**Fix:** Initialize fresh state whenever the originating activation changes. Clear connection state alongside `ResetGroup::AccountProfile`, which already has the desired identity-change and sign-out semantics while preserving local-wipe and same-account-refresh behavior.

A new reset group is unnecessary.

### 10. Status observation needs explicit lifecycle handling

`src/gui/worker.rs:3253–3259,3287–3295,3480–3516` · `src/socket.rs:1280–1291`

The supervisor currently samples `status.borrow()` after receiving a socket event or waiting up to 1.5 seconds. A watch channel can collapse intermediate transitions. The no-link branch also covers both signed-out sessions and sessions missing usable credentials.

**Fix:** Observe status changes independently alongside socket events, retry requests and the existing supervisor checks. Publish the initial snapshot, handle watch closure without spinning, preserve E2’s terminal rejection processing, and define what happens when an authenticated account has no usable link.

## Low severity — UI and rule compliance

### 11. Banner placement and palette need more precise specification

`src/gui/workspace.rs:6273–6285,6332–6334,6374–6380` · `src/gui/theme.rs:29–34,109–115` · `src/gui/type_scale.rs:9–16`

The conversation header is inside the selected-thread and unlocked-thread branches. Inserting the banner immediately before that header excludes empty and locked conversations.

Place it inside the central panel, before the `thread_meta` conditional. Allow wrapping on narrow windows.

- **R13:** `TextRole::Label` is valid. Apply it to both message and retry button.
- **R14:** Use `warning_bg`, `warning_fg`, `warning_border`. For danger, use `pal.soft_tint(pal.danger)` with `pal.danger_text`. There is no `danger_bg` or `danger_fg`.
- Keep `connection_state.rs` independent of egui and GUI palette types.
- The proposed UI strings satisfy the Vietnamese language requirement.

## Required regression tests

The proposed transition table and source-code checks are useful but insufficient. Add behavioral tests under `tests/connection_state_regressions.rs`, following the paused-clock patterns in `tests/ws_stall_regressions.rs:317–398` and `tests/ws_supervisor_regressions.rs:59–88`.

| Scenario | Required assertion |
|---|---|
| 2,999 ms / 3,000 ms | Hidden / visible |
| Attempts 1 → 2 → 3 | Original outage timestamp survives |
| Visible reconnecting → offline | No disappearance or second delay |
| Recovery before visibility deadline | No delayed banner |
| A → B → A | Old activation events rejected |
| B status before `AccountSwitched` | Latest snapshot restored after adoption |
| Same stamp, replaced generation | Old retry and status discarded |
| Retry during transport backoff | Exactly one immediate attempt |
| Repeated retry during HTTP verification | No additional confirmation or socket |
| Retry queued before account switch | No effect on the new account |
| Confirmed expiry | Login-screen reason visible without retry |
| Closed watch channel | No busy loop |
| Local wipe / logout / refresh | Correct reset semantics |

Use fake channels, paused Tokio time and in-memory transports. No live network or real session access is necessary.

**Verification:** The current uncommitted E2 tree passes `python -B scripts/check_invariants.py` with zero violations. I verified the R7 count separately. This was a read-only design review. E3 has not been implemented or runtime-tested.

## VERDICT: FAIL

Resolve findings 1–7 before implementation. The highest priority is defining an account-bound retry mechanism that actually interrupts transport backoff while preserving E2’s authentication safeguards.
