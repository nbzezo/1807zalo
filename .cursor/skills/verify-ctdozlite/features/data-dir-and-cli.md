# Data Directory & CLI

`1807zalo` resolves isolated per-instance storage directories via `--data-dir`, exposes its build version on `--version`, and refuses to open its loopback REST/MCP listener unless `CTDOZLITE_API_TOKEN` is configured.

## Sub-features

- `cli-version` prints `1807zalo v<semver>` and exits cleanly without opening a window or data directory.
- `cli-data-dir` resolves `--data-dir <path>` before creating session/cache files and echoes the resolved directory via `--print-data-dir`.
- `api-token-guard` fails closed when `--api-port <port> --api-only` is invoked without a non-empty `CTDOZLITE_API_TOKEN`.

## How to get to it (user POV)

- Run `1807zalo --version` from a terminal.
- Run `1807zalo --data-dir <path> --print-data-dir` from a terminal or launcher wrapper.
- Run `1807zalo --data-dir <path> --api-port <port> --api-only` without `CTDOZLITE_API_TOKEN`.

## Driving it with verify_ctdozlite.py

Preconditions:

- `1807zalo` binary is compiled and executable.
- `launch` has initialized `--evidence-dir/instance.json`.

- **Version output.** Run `python -B .cursor/skills/verify-ctdozlite/scripts/verify_ctdozlite.py drive-cli --evidence-dir <proof-dir>`. Exit code is `0` and stdout begins with `1807zalo v`.
- **Isolated storage resolution.** In the same run, `--data-dir <tmp> --print-data-dir` exits `0` and resolves to the exact temporary directory rather than the default OS storage folder.
- **Missing API token rejection.** Invoking `--api-port <port> --api-only` with `CTDOZLITE_API_TOKEN` unset exits non-zero immediately without binding the loopback socket.
- **Proof.** Evidence is stored in `<proof-dir>/cli_proof.json` showing exit codes, resolved paths, and error output.

## Gotchas

- Passing an empty `--data-dir ""` fails early by design.
- On Windows without `--data-dir`, `1807zalo` falls back to the persistent registry/cwd directory; always pass `--data-dir` when verifying so live sessions are untouched.
