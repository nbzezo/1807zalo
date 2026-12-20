## Round-1 S items

| Item | Status | Assessment |
|---|---|---|
| #1 Shared login-attempt generation | **Not fixed** | Both methods use tickets, but superseded tasks can still affect credentials and publish stale GUI events. |
| #2 Atomic session installation and poll replacement | **Fixed** | `src/gui/worker.rs:1196–1211` performs installation, generation replacement, capture and activation under one session guard, without network awaits. |
| #3 Initial poll uses the installed generation | **Fixed** | `src/gui/worker.rs:5037–5043,8978–8984` locks the captured generation. Mute and archived synchronization also receive generation checks. |
| #4 Regression tests and R6 | **Fixed** | The revised source assertions match the implementation. All 14 repository invariants pass. |
| #6 Missing password login information | **Fixed** | `src/gui/worker.rs:8879–8886` handles errors and absent `data` with a sanitized Vietnamese failure event and repaint. |

## New findings

### Blocker

1. **Superseded authentication can modify the winning session’s cookies.** `src/gui/worker.rs:4888–4910,8873–8888`, `src/session.rs:647–651,1044–1049`

   `Session::clone()` shares the HTTP clients and cookie jar. A superseded QR attempt can explicitly seed its credentials into the password attempt’s jar before `install_login` rejects its ticket. Conversely, a failed password attempt can leave credentials in the shared jar. `effective_zpw_sek()` falls back to that jar when explicit credentials are absent.

   **Fix:** Give each authentication attempt independent HTTP clients and a cookie jar, preserving the device identity and runtime settings. Publish the winning session together with its jar. Add an offline regression proving that a losing attempt cannot change the winner’s cookies.

2. **Login installation and GUI publication can become inconsistent.** `src/gui/worker.rs:4922–4955,8893–8921`, `src/gui.rs:6588–6634`

   After `install_login` releases the session guard, the task resets shared synchronization state, writes the account snapshot and sends an unconditional `LoginSuccess`. A newer login can install and publish during that interval. The older task can subsequently send its success, causing the GUI to restore the older UIN while the worker holds the newer session. The GUI only suppresses success during an explicit account switch.

   **Fix:** Bind success events to the installed generation and validate them when consumed. Keep shared synchronization resets within the protected installation or guard them against replacement.

### Should-fix

3. **Starting password login leaves an unusable QR code visible.** `src/gui/worker.rs:8864–8868,5103–5126`, `src/gui.rs:6561–6587,12025–12034`

   Password submission invalidates the QR ticket without cancelling or retiring its displayed code. After a failed password attempt, the user can return to that QR code, scan it and confirm successfully on the phone, only for `install_login` to silently reject it. A late QR failure can also clear the newer password attempt’s progress indicator.

   **Fix:** Cancel the superseded QR task, expire its displayed code and reject stale QR progress and failure events. Apply equivalent ownership checks to password failures at `worker.rs:9020–9023`.

4. **A null login-information payload bypasses the new failure handler.** `src/gui/worker.rs:8879–8888`, `src/login.rs:245–251,265–318`

   `{"error_code":0,"data":null}` produces `Some(Value::Null)`. Configuration proceeds and the worker can report success using incomplete credentials.

   **Fix:** Require an object-valued `data` before applying configuration. Add regression cases for null and malformed payloads.

### Nit

None.

## Verification

- Reviewed the tracked diff and all three untracked files against `fe8205d`, the round-1 findings, scope classification and revision-2 design.
- `python -B scripts/check_invariants.py` and `git diff --check HEAD` passed.
- Independently checked the revised source-test anchors. Cargo tests were not run under the read-only constraint.
- No files were modified.

VERDICT: FAIL
