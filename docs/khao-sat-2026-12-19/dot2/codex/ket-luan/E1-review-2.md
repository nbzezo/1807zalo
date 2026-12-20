All scoped round-1 S items are fixed:

| Item | Status | Evidence |
|---|---|---|
| #1 Replace socket when proxy changes | **Fixed** | Revokes the old owner; supervisor and rejection checks include proxy identity. `src/gui/worker.rs:9594`, `src/ws_supervisor.rs:41` |
| #2 Playback uses applied proxy | **Fixed** | Video and voice query the live session; timeout blocks downloading. `src/gui/workspace.rs:8736,8840` |
| #5 Reject proxy URIs reqwest would discard | **Fixed** | Validates the canonical URI against both parsers. `src/session.rs:679,731` |
| #8 English logs | **Fixed** for the scoped requirement | Socket diagnostics use sanitized English codes. `src/socket.rs:1371,1403` |
| #9 Strict tunnel replies | **Fixed** | Checks HTTP status format, SOCKS authentication version, reserved byte, and bound address. `src/proxy_tunnel.rs:236,348,395` |
| #12 IPv6 formatting | **Fixed** | Strips brackets for addresses and adds them once for CONNECT. `src/proxy_tunnel.rs:108,224` |
| Additional regression tests | **Fixed** | Added offline parser, URI, IPv6, identity, and restoration cases. `tests/proxy_tunnel_regressions.rs:276` |

The additional invalid-saved-proxy restoration fix also fails closed by inspection: it preserves the invalid setting and blocks shared HTTP clients. `src/session.rs:802,1003,1388`

New findings: no blockers, should-fix issues, or nits within the agreed scope. Deferred H items do not affect this verdict.

Verification: all 14 invariants and `git diff --check HEAD` passed. The existing test executable passed 28 tests. Skipped the restoration test because it writes a log; no rebuild, live-network testing, or file modifications.

VERDICT: PASS
