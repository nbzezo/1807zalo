The sequence-number fix correctly prevents an older completion from clearing a newer switch’s shared flag. The stale-event path now releases its own flag. I found no blocker in the production changes.

### Should-fix

1. **An older completion can still disrupt a newer GUI switch.** `src/gui.rs:7283–7296, 7310–7314, 7334` and `src/gui/worker.rs:4085–4091`

   The shared flag is protected by `seq`, but the GUI unconditionally clears `account_switch_in_flight`. `AccountSwitchFailed` carries no sequence number and can initiate reconciliation for an obsolete request.

   For example, while a switch is pending, entering Add Account and returning to the previous account can queue another switch. A delayed failure from the first request can then initiate a fresh QR login behind the second switch.

   This is a pre-existing race that the new sequence mechanism only partially addresses. Track the pending sequence in the GUI, include it in failure events, and ignore superseded completions before changing GUI state or initiating reconciliation. Add an overlapping-switch regression test covering both success and failure.

2. **The revised Đợt 1 assertions miss an early flag release.** `tests/account_bound_sends_regressions.rs:156–162` and `tests/switch_flag_release_regressions.rs:105–121`

   I confirmed through in-memory mutation checks that inserting an unconditional `finish_switch(seq)` immediately before the stale-epoch condition passes the revised predicates. The original assertion rejected the equivalent mutation. An extra worker release immediately before sending `AccountSwitched` also escapes detection.

   Assert exactly two completion calls across the entire GUI success-event arm, with one inside the stale branch and one after identity installation. Assert exactly one completion across the worker switch arm, inside the failure branch.

   The generation-cell and WebSocket assertion updates preserve their original checks.

### Nit

3. **The Windows verification overstates the measurements.** `tests/switch_flag_release_regressions.rs:3–6` and `docs/khao-sat-2026-12-19/dot2/T1c-xac-minh.md:5–13`

   The test comment claims every redraw was received. The recorded results are 30/31 minimized and 31/35 parked. Redraw coalescing may explain the difference, but those counts alone do not establish guaranteed delivery of an isolated wake-up.

   Correct the comment and document a single-event test after the minimized window has become idle, with no subsequent repaint requests.

### Verification

- All 14 repository invariants passed.
- All 11 targeted tests passed using the existing T1c build artifacts.
- No new secret exposure, prohibited lint suppression, GUI panic calls, wire changes, or cipher changes found.
- The new mutex protects only sequence arithmetic and atomic operations. No I/O or asynchronous work occurs under it.
- No fresh compilation or independent Windows redraw experiment was performed during this read-only review.

VERDICT: PASS
