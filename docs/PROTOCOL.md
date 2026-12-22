# Protocol contracts

## HTTP / MCP

The implemented MCP protocol identifier is `2025-11-25`. The deployment is stateless request/response Streamable HTTP. A compatible client must support pre-provisioned bearer credentials and this transport subset; there is no OAuth discovery flow, SSE stream, server-initiated sampling, resources API or session-ID store.

| Route | Behavior |
|---|---|
| `POST /mcp` | Authenticated JSON-RPC; JSON response, or 202/no body for a notification |
| `GET /mcp` | Authenticated 405 with `Allow: POST`; no SSE |
| `GET /health` | Authenticated service/version/state information |
| Relay `GET /tunnel` | WebSocket upgrade with device token and exact `X-Device-ID` |

Provide `Authorization: Bearer <64-hex-token>`, `Content-Type: application/json`, and `Accept: application/json, text/event-stream`. After initialization, provide `MCP-Protocol-Version: 2025-11-25`. All browser `Origin` headers are rejected. Request bodies are limited to 16 KiB; tunnel responses are limited to 64 KiB. The embedded HTTP tool catalog is streamed rather than buffered as another large JSON tree.

Supported methods are `initialize`, `ping`, `tools/list`, and `tools/call`. Initialization declares only tool capability and the real `flipper-mcp` identity/version. Only absent IDs are notifications. IDs are bounded strings or integer JSON values; null, fractional and Boolean IDs are rejected. Batch arrays are not supported. Invalid shapes do not execute a tool. In `tools/call`, an unknown or disabled tool, a missing name and non-object `arguments` are JSON-RPC errors (`-32602`); rejected argument values return a normal result with `isError: true` and the reason, so that a model can correct them. Neither reaches the device. Notifications are acknowledged and ignored, including anything that resembles a side-effecting call.

The relay is intentionally one-device, single-flight. Offline returns 503, concurrent requests 409, lost connection 502, and expired requests 504. The board pings every 20 seconds; after 60 seconds without any frame from it, the relay closes the tunnel so that the board can reconnect. A gateway error can mean the physical operation's outcome is unknown. Do not retry a mutation merely because an HTTP request failed.

The bundled `scripts/test-connection.py` performs only initialization and discovery; it never calls physical tools. Set `FLIPPER_MCP_TOKEN` locally. HTTP requires the explicit `--allow-local-http` switch; redirects and ambient HTTP proxies are disabled to avoid forwarding credentials unexpectedly.

## UART companion protocol

The UART is 115200 baud. Frames terminate in LF; at most **2047 bytes before LF** are accepted. A final CR is tolerated. NUL, overflow, malformed IDs and invalid UTF-8 are rejected. On overflow, discard through the next newline; never execute a truncated prefix. The two components must both use the 1.0.1 handshake.

```text
FAP -> ESP: PING|1.0.1
ESP -> FAP: PONG|1.0.1

ESP -> FAP: CLI|<positive-u32-id>|<validated-command>
ESP -> FAP: WRITE_FILE|<positive-u32-id>|<sandbox-path>|<encoded-text>
FAP -> ESP: CLI_OK|<same-id>|<encoded-result>
FAP -> ESP: CLI_ERR|<same-id>|<encoded-error>

FAP -> ESP: CMD|<local-command>
FAP -> ESP: CONFIG|ssid=...|password=...|device=...|relay=...|wifi_auth=...|token=...|allowed_tools=...
ESP -> FAP: ACK|cmd=<command>|result=<result>
ESP -> FAP: STATUS|ip=...|server=...|device=...|ver=...|relay=...
ESP -> FAP: TOOLS|<comma-separated-authorized-tool-names>
ESP -> FAP: LOG|<encoded-log-message>
```

Payload escaping is percent-based and single-pass: `%` → `%25`, `|` → `%7C`, LF → `%0A`, CR → `%0D`. Literal backslash sequences remain literal. NUL is unsupported. Invalid/incomplete percent sequences fail; this is not URL form encoding (`+` is not space). Configuration is split into fields **before** decoding values, so passwords containing `|`, `%`, or `=` remain data.

The board sends `STATUS` every five seconds, followed by one `LOG` line for each entry of its complete log buffer. The first `LOG` after a `STATUS` therefore replaces the companion's log view.

The local command set is `start`, `stop`, `restart`, `refresh_tools`, `status`, and `reboot`. It is not exposed as a network raw-command tool. `start`/`restart` cannot bypass a configuration-required reboot. Control acknowledgements identify the command but are not full independent transaction IDs; the companion issues its UI requests synchronously and does not blindly retry an uncertain outcome.

## Operational limits

| Item | Bound / behavior |
|---|---|
| Tool request | 16 KiB JSON envelope |
| UART line | 2047 bytes before LF |
| Flipper operation | One outstanding transaction; normal 12 s timeout, bounded overrides up to 35 s |
| Long native operation | NFC emulation currently occupies the worker for up to 30 s |
| Relay operation | One outstanding request; 45 s deadline |
| Relay tunnel | Closed by the relay after 60 s of silence; the board retries after 2 s, doubling to 60 s, and starts over after a session of at least two minutes |
| Sub-GHz key | 1–16 hex digits; each digit counts as four bits, so other key lengths (for example 10-bit Linear) are rejected |
| Text file write | 256 UTF-8 bytes; no NUL; checked write length, not crash-atomic replacement |
| Text file read | 511 bytes maximum; oversized/binary-invalid content fails |
| Paths | 200 ASCII bytes, canonical, under `/ext/apps_data/flipper_mcp/files` |
| IR raw | At most 128 timing entries, total at most 1 s, deterministic carrier/duty limits |
| BLE text | Printable ASCII and bounded native typing duration; no unbounded script interpreter |
| Tool opt-in list | At most 1024 bytes, exact names, no duplicate/unknown/empty CSV entries |

Power-off/reboot replies acknowledge acceptance before the device changes state; they do not prove the terminal state. Native file-save and emulation tools require appropriate valid files in the sandbox. No protocol adapter automatically repairs, downloads, executes, or creates missing firmware features.

## Optional Marauder diagnostic contract

With the `marauder` build feature and a separately connected compatible MCU, the adapter sends only a correlated `protocolinfo --machine <transaction>` probe. It expects the documented `@MARAUDER:` JSON response with protocol 1, the matching transaction, `command=protocolinfo`, `status=success`, `code=OK`, firmware identity and an array of capability strings. An optional `> ` prompt prefix is tolerated. Timeout is 3 seconds; total observed output is bounded. No response falls back to a raw command channel.

This describes an implemented source adapter, not a verified device integration. It does not claim coverage of the other 61 commands in the upstream inventory.
