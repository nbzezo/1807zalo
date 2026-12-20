**Blocker** — None.

**Should-fix**

1. **The regression test misses disabled CI gates** (`tests/ci_workflow_regressions.rs:6–13`). Its substring assertions still pass if the Linux job is removed, Windows gets `if: false`, or Clippy gets `continue-on-error: true`. I verified all three cases using in-memory YAML mutations. Assert that both jobs exist and that Windows and its required steps remain unconditional and blocking.

**Nit**

2. **The Windows job assertion extends to the end of the file** (`tests/ci_workflow_regressions.rs:7–13`). Adding an unrelated subsequent job with `needs: test` incorrectly fails this test. Limit the inspected block to the next sibling job or parse the YAML structurally.

**Verification:** The YAML parses successfully. The existing Linux job, triggers, permissions, concurrency and CMake environment are unchanged. The Windows job matches the E9 design and runs independently. No application code, account lifecycle, GUI, logging, protocol or cipher changes were introduced. No repository rule violations found.

Static review only. GitHub execution remains unverified, as required. No files were modified or pushed.

VERDICT: PASS
