# Security and authority boundaries

## Intended deployment

This source baseline is for explicitly authorized hardware on a controlled network. It has not undergone a completed firmware build, hardware validation, or external security audit. The version number is not a certification.

The board listens on plaintext HTTP. A bearer token does **not** encrypt traffic: another party able to observe that LAN may recover the token and commands. Do not expose port 8080 to the Internet or use an untrusted WLAN. Remote clients require HTTPS through a correctly configured TLS reverse proxy; the board connects to `wss://.../tunnel` with certificate/hostname verification. SNTP is initialized for TLS time validation. End-to-end certificate and reconnect behavior must still be tested on the actual firmware.

The relay defaults to loopback. Non-loopback binding requires explicit `FLIPPER_MCP_ALLOW_NETWORK_BIND=true` and still requires network isolation/TLS. There is no automatic proxy, ACME setup or cloud deployment. Provision a different relay client token from the device token. A relay settings file (`--env-file`) must be private to its owner (`chmod 600`); the relay refuses group- or world-readable files, and its errors name keys and line numbers, never values. The Mac app creates its settings file with mode `600` in a folder with mode `700`; neither the menu nor the log ever shows a token. The board's `api_token` is also its tunnel device token in this revision: local token holders are therefore trusted at the device-authentication boundary as well.

## Implemented controls

- Exactly 64 hexadecimal characters for a bearer token; no usable default token. Token comparison is constant-time for same-length input. Authorization is required for MCP and health endpoints; a WebSocket device also supplies the expected device ID.
- Requests with any browser `Origin` are rejected. There is no wildcard CORS. This intentionally excludes browser-based MCP clients rather than silently trusting them.
- Only a fixed, typed catalog can execute. Nine read-only tools are default-enabled; all other retained definitions require an exact locally provisioned allowlist. Unknown, duplicate or removed names fail validation.
- Validation precedes UART access: known arguments only, type/enum/numeric bounds, strict command-field characters, path scope, radio bands, durations, text limits and structured responses.
- Notifications never execute tools. There are no raw command, pseudo-C, custom-template, dynamic app-discovery or network-provisioning endpoints.
- Single-flight physical adapters; no automatic mutation retry. Stale IDs cannot complete a new relay transaction. UART timeout/framing uncertainty quarantines the adapter; relay timeout/cancellation closes the ambiguous tunnel session.
- The shared file root is `/ext/apps_data/flipper_mcp/files`; text writes are at most 256 bytes and reads at most 511 bytes. Oversized operations fail, rather than silently truncating. Configuration files are outside the exposed file root.
- Normal tool logs contain tool name and OK/ERR only, never arguments, returned content or credentials. Device identity is explicit; there are no building-management aliases or spoofed vendor identities.

## Limits that remain

Local provisioning proves access to the companion/SD card, not a person's organizational authorization. A globally enabled tool is not a per-user, per-target or per-engagement policy. This revision has no OAuth authorization server, per-client roles, token rotation protocol, secure boot setup, flash/NVS encryption setup, tamper-proof audit log, RF regulatory database, or emergency hardware interlock. It is unsuitable for multi-tenant/untrusted clients without further design and verification.

The SD provisioning file and NVS credentials are not encrypted by this application. Protect the SD card and hardware; remove the provisioning file after successful setup if appropriate for your operational process. Do not upload real configurations, RF captures, identifiers, credentials, or filled-in environment files. Secret buffers are cleared on some paths but the implementation makes no complete secure-erasure guarantee.

A stop command prevents new admissions, not an operation already running in native code. The Flipper worker can be occupied for up to approximately 30 seconds by a bounded operation. Power-off/reboot acknowledgement is a request acceptance, not proof that the device reached the requested final state. A timeout, disconnect, or lost acknowledgement can leave an operation's outcome unknown. Do not retry side effects automatically.

File writes are bounded and checked, but not a crash-atomic filesystem transaction. Failure may leave a partial file. Binary transfers are unsupported; invalid UTF-8 device output fails. Hardware constraints, analog GPIO behavior, RF permission checks enforced by the Flipper SDK, and persistent BLE modes must be exercised on the exact device/SDK combination.

The upstream ESP WebSocket client's destructor logs shutdown failures instead of panicking (`esp-idf-svc` 0.54.3), and `esp_websocket_client` 1.9.0 waits for its task before freeing the client; disconnect handling still needs a fault-injection test on a board.

`esp_websocket_client` 1.9.0 follows HTTP redirects during the upgrade and would resend the bearer token to the address in the answer. The firmware puts its own function in front of the one that the component connects with, so that a redirect is a failed connection; see [`docs/BUILD.md`](docs/BUILD.md#toolchain-requirements). The board speaks only IPv4. Messages of ESP-IDF's WebSocket transport are switched off, because it logs the whole upgrade request, with the token, when it cannot send it. These three were checked in the sources and in the compiled firmware, not on a board. The wrapper's fragmented-frame behavior also requires real-server interoperability testing. No release-readiness claim is made until those gates pass.

## Reporting

Report issues privately to the maintainer using the repository owner's established contact channel. No private reporting address has been configured in this supplied archive. Provide version, affected component, minimal reproduction, and redacted logs; do not include live tokens or private capture data.
