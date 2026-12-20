| Round-1 S item | Status | Verification |
|---|---|---|
| #1 Shared login-attempt generation | **Fixed** | Installation rejects superseded tickets. GUI success follows the installed marker and QR discard mark; other tagged events require the current ticket (`src/login_attempt.rs:66,89`, `src/gui.rs:877`). |
| #2 Atomic installation and poll replacement | **Fixed** | Installation, generation replacement, activation and success publication share one session guard, without network awaits (`src/gui/worker.rs:1196`). |
| #3 Initial poll uses captured generation | **Fixed** | Both paths retain their installed generation; later publication, mute and archived synchronization check ownership (`src/gui/worker.rs:5058,8979`). |
| #4 Regression checks and R6 | **Fixed** | Revised source assertions match the implementation. All 14 repository invariants pass (`tests/generation_cell_regressions.rs:164,300`). |
| #6 Missing password login information | **Fixed** | Errors, missing data and non-object data produce a sanitized Vietnamese failure event and repaint (`src/gui/worker.rs:8904`, `src/login.rs:263`). |

The round-5 blockers no longer apply:

- Cancellation preserves the installed marker, allowing A’s installed success to reach the GUI when replacement B fails.
- All six marker-clearing sites hold the session lock, including account switching.
- The retirement command and its automatic file-deletion path are removed.

New findings: **blocker — none; should-fix — none; nit — none.** The shared cookie jar remains deferred.

Reviewed the tracked diff and all untracked files against `fe8205d`. Invariants, `git diff --check HEAD`, and independent source assertions passed. Cargo tests were not run under the read-only constraint. No files were modified.

VERDICT: PASS
