| Round-1 S item | Result |
|---|---|
| **#1 — Bound banner height** | **Fixed.** Fixed 30 px allocation, clipping and truncated text prevent panel expansion. |
| **#2 — Repaint at thresholds** | **Fixed.** Hidden and visible banners schedule repaint at the next threshold, including during authentication cooldown. |
| **#3 — Retry affects only the current wait** | **Fixed, including the round-2 blocker.** Tickets carry process-wide monotonic wait IDs. The socket checks the ID when consuming a request, so stale tickets cannot shorten another wait. |
| **#4 — Carry link generation** | **Fixed.** Board reads and retry validation check the live generation; replacement links publish their initial state immediately. |
| **#5 — Reject late HTTP snapshot writes** | **Fixed.** Updates require matching account, generation and outstanding rejection token. |
| **#7 — Use TextRole::Label** | **Fixed.** Both banner text and retry button use `Label`. |

No new **blocker**, **should-fix**, or **nit** findings within scope.

Verification: reviewed the full tracked diff and all four untracked files. All 14 invariants and `git diff --check` passed. Existing prebuilt binaries passed **25 connection-state tests and nine retry tests**, including both new stale-ticket regressions.

Not rerun under read-only constraints: compilation, Clippy and the active supersession test, which writes logs. No files changed.

VERDICT: PASS
