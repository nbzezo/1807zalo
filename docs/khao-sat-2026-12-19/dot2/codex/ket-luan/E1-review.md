## Blockers

1. **Applying a proxy leaves the existing WebSocket connected directly.**  
   `src/gui/worker.rs:9540–9557`, `src/socket.rs:1338–1344`, `src/ws_supervisor.rs:22–34`  
   The socket captures an immutable session snapshot. `SetProxy` updates the live session without revoking the socket or changing its identity. A previously direct socket can remain direct indefinitely, including subsequent reconnects.  
   **Fix:** Revoke the active socket when the effective proxy changes and include a proxy configuration generation in supervisor identity and rejection checks.

2. **Video and voice downloads can bypass the account proxy.**  
   `src/gui/workspace.rs:8735,8833`, `src/gui/modals.rs:3745`  
   Both downloads read `self.settings.proxy_url`, which is an editable settings field. Clearing that field without applying the change makes playback connect directly while the session still requires a proxy. Account switching can also leave this field stale.  
   **Fix:** Obtain the effective proxy from an account-bound session snapshot through the worker. Keep the editable value separate from the applied configuration.

3. **Invalid proxy configuration silently becomes direct during session initialization.**  
   `src/session.rs:872–875,1280–1283`, `src/gui.rs:3470–3472`, `src/background_accounts.rs:158–161`  
   Environment proxy parsing discards errors, and saved-session and GUI restoration ignore `set_proxy` failures. Consequently, `route_for(None)` can select direct for an account with an unusable configured proxy. This also affects background accounts.  
   **Fix:** Propagate configuration failures or retain an explicit blocked state. Only an intentionally empty configuration should permit direct connectivity.

4. **Switching accounts can retain the previous account’s proxy.**  
   `src/gui/worker.rs:1312–1325,4045–4062,9540–9557`, `src/session.rs:1280–1283`  
   `fresh_session_like` copies A’s proxy before loading B. Because restoration only applies the saved proxy when the current value is `None`, B’s configured proxy is ignored whenever A has one. Additionally, an unbound asynchronous `SetProxy` task can modify B after being issued for A.  
   **Fix:** Distinguish explicit process-wide overrides from account settings. Restore B’s own proxy and bind proxy updates and their completion events to the originating account and login generation.

5. **A malformed SOCKS proxy can produce a direct HTTP connection.**  
   `src/session.rs:694–696,751–775`  
   The locked `reqwest 0.12.28` accepts proxy URLs through `url::Url`, but its `hyper-util 0.1.21` matcher subsequently parses them as `http::Uri`, silently discarding failures. For example, `socks5h://bad%20host:1080` passes the former parser and fails the latter. With no matching proxy, reqwest’s connector takes its direct path. This affects the newly proxied temporary clients and shared HTTP clients.  
   **Fix:** Validate the canonical proxy URI against the connector’s URI requirements before constructing the client. Reject unsupported host encodings and add an offline regression for this case.

6. **ZInstant requests can use another account’s connection and database.**  
   `src/gui/worker.rs:7552–7587`, `src/gui.rs:4417–4421,8159–8183`  
   The command carries no originating account. If A queues a card and B becomes active before the spawned task acquires the session lock, A’s URL is fetched through B’s proxy, potentially directly. Completion also selects the current account’s database and emits an unguarded GUI event.  
   **Fix:** Capture the originating `AccountStamp` and login generation at enqueue time. Validate both before fetching and applying results. Use the originating account’s database path and discard stale completions.

## Should-fix

7. **Voice playback can save A’s attachment into B’s cache.**  
   `src/gui/workspace.rs:8833–8836,11730–11746`  
   The detached thread obtains `active_uin()` after downloading. Switching accounts during a slow proxy request can redirect the completed file into another account’s directory and launch playback after logout.  
   **Fix:** Capture account identity and generation before spawning. Cancel or discard stale work before writing and opening the file.

8. **Proxy failures are largely invisible to users, and new logs violate the language contract.**  
   `src/socket.rs:1370–1373,1402–1405`, `src/proxy_tunnel.rs:77–84`, `src/gui/workspace.rs:8742–8757,11713–11730`  
   Vietnamese `ProxyError` text is interpolated into English log lines. The socket supervisor publishes only generic reconnect status. Video failures leave the player waiting for a file indefinitely, and voice failures silently return.  
   **Fix:** Use sanitized English diagnostic codes for logging and Vietnamese account-bound error events for the GUI. Clear pending playback state on failure.

9. **The tunnel parsers accept malformed success replies.**  
   `src/proxy_tunnel.rs:231–244,280–283,315–334`  
   `garbage 200 OK\r\n\r\n` is accepted as an HTTP tunnel. SOCKS authentication accepts an invalid version with a zero status, and CONNECT ignores the reserved byte.  
   **Fix:** Validate the HTTP status-line format, RFC 1929 response version and SOCKS5 reserved byte. Reject malformed replies before starting TLS.

10. **Credential redaction is incomplete across the settings and session types.**  
    `src/session.rs:627–644`, `src/gui.rs:2097–2099,2209`  
    The new `ProxyTarget` debug implementation correctly hides authentication. However, the existing derived `Debug` implementations for `SavedSession` and `AppSettings` still expose raw authenticated proxy URLs.  
    **Fix:** Remove unnecessary `Debug` derives or implement redacted formatting. Add synthetic credential tests for both types.

11. **Regression tests do not exercise the critical failure paths.**  
    `tests/proxy_tunnel_regressions.rs:177–241`  
    Source-string assertions establish that helper calls exist, but cannot detect the routing and lifecycle failures above. The suite also misses stalled tunnel cancellation, oversized CONNECT headers, malformed SOCKS authentication, successful unauthenticated SOCKS, and IPv6 target encoding.  
    **Fix:** Add deterministic tests using injected connectors, `tokio::io::duplex`, paused time and synthetic session snapshots. Cover direct-to-proxy changes, A→B switching, same-UIN relogin, invalid restored proxies and cancellation during handshake. Assert zero direct dial attempts whenever a proxy is configured.

## Nit

12. **IPv6 WebSocket targets receive duplicate brackets.**  
    `src/socket.rs:1381`, `src/proxy_tunnel.rs:183–187,205–209`  
    `Url::host_str()` retains IPv6 brackets. HTTP CONNECT adds another pair, and local SOCKS resolution receives a bracketed IP literal.  
    **Fix:** Extract the target using `Url::host()` and format brackets only when constructing an HTTP authority.

## Verification

- Reviewed the complete tracked diff and both untracked files against `fe8205d`, including the main repository’s E1 plan and design.
- `python -B scripts/check_invariants.py` passed all 14 checks. `git diff --check HEAD` passed.
- No new GUI-thread network blocking, lint suppressions, GUI unwraps, or Zalo wire/cipher changes found. The existing handshake deadline and socket-owner cancellation mechanism remain intact.
- Cargo tests were not executed because this review was strictly read-only. No files were modified or network connections opened.

VERDICT: FAIL
