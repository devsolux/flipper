# Architecture and responsibility ownership

## Data flow

The ESP32-S2 owns the MCP server and physical-device policy. HTTP and WebSocket transports authenticate envelopes, enforce framing/size constraints and deliver JSON-RPC to the same server. The server validates the RPC shape and the protocol metadata that every request carries, checks its local enabled flag, selects an exact tool definition, validates arguments, and acquires the relevant adapter without waiting in an unbounded queue. A tool implementation deterministically compiles its structured arguments into the companion's narrow protocol. The Flipper FAP executes native SDK functions and returns a correlated result.

There is no AI call inside this execution path. A caller's model may propose a tool invocation; that proposal has no authority over authorization, bounds, state, radio limits or execution guarantees.

| Component | Sole primary responsibility | Explicitly not responsible for |
|---|---|---|
| `security.rs` + fixed registry | Validate local policy, typed arguments, paths and hard limits | Natural-language authorization or dynamically trusting upstream text |
| MCP core | RPC semantics, tool discovery/calls and common enabled gate | Choosing network destinations or inventing native commands |
| HTTP / WSS transport | Authentication, envelope delivery and transport limits; over HTTP also comparing the MCP headers with the body | Duplicating device policy |
| `FapProtocol` + UART transport | Exclusive framed I/O, correlation, deadlines and uncertainty quarantine | Stock CLI prompt scraping or silent retry |
| Native FAP | Flipper SDK operations, companion UI and physical configuration handoff | Network authentication, model interpretation or generic C execution |
| Relay | One authenticated device connection, one outstanding request, correlation, disconnect cleanup, graceful stop and validated restart (optionally from a desktop tray) | Multi-device routing, tool policy, session replay or execution retries |
| Optional Marauder adapter | A correlated `protocolinfo` probe to a separate MCU | Assuming every upstream CLI command has a working MCP executor |

## Startup and configuration

The companion takes UART/expansion ownership and sends `PING|1.0.0`. The board waits before sending traffic. Configuration is read from the companion's SD path, passed as a complete framed record, validated against a candidate copy, saved as one NVS string, then acknowledged. Only a valid SSID, bearer token and tool configuration allow normal service startup. WiFi is **station mode only**; there is no hidden AP fallback or captive portal.

On a later configuration change, both local and relayed admissions are disabled. Restarting the HTTP listener does not bypass this requirement: the board must reboot into the saved configuration. There is no migration from older NVS namespaces or old UART formats.

Native UART pins are TX43/RX44 on the ESP32-S2, with USB CDC used for logs rather than injecting console messages into the companion UART. Optional Marauder diagnostics use UART1 TX1/RX2 at the configured transport rate. Board routing, voltage, power budget, shared ground and expansion conflicts require physical validation; no secondary MCU is assumed to be present.

## Concurrency and state

The Flipper registry admits one operation at a time. An overlapping operation returns `DEVICE_BUSY`; it is not queued and replayed later. An admitted operation waits only while the board exchanges commands, status or logs with the companion over the same UART. The optional Marauder adapter owns a different mutex because it owns a different physical UART. No stage adds another reasoning layer.

Each Flipper command uses a monotonic positive transaction ID. Only the matching reply can complete it. Partial lines survive read timeouts; oversized/NUL/malformed lines are dropped or cause a fail-closed error. A physical timeout or framing uncertainty quarantines that adapter until restart. A native `CLI_ERR` is an explicit failure and does not itself imply loss of framing synchronization.

The relay is the only component that sees a remote client's HTTP headers, so it compares them with the body using the same code as the board (`mcp/protocol.rs`) before anything is forwarded. It does not look at tool permissions or arguments. The relay remaps client request IDs to unique internal IDs and preserves the original numeric/string ID in the response. It registers pending state before sending. A generation identifier ties cleanup to the exact WebSocket connection, so an old disconnect cannot clear a replacement session. Dropping an in-flight HTTP request, reaching a timeout, or losing the device removes pending state and closes an ambiguous session. Mutating commands are never automatically retried. A board that lost power or WiFi cannot close its connection, so the relay drops a device session after 60 seconds without a received frame; otherwise the stale session would block the board's own reconnection.

The WiFi driver does not reconnect by itself. The main loop checks the station every 15 seconds and starts a new connection attempt when it is down.

Stopping the relay (tray Quit, a quit request from macOS, `SIGINT`/`SIGTERM`) first marks it closed: new requests receive "not queued" and new device sessions are refused. The listener stops, the admitted request finishes or times out, and only then is the tunnel closed. A restart (tray Restart, `SIGHUP`) loads and validates settings before that stop, so invalid settings leave the running relay untouched. A restart builds fresh relay state; no pending entry or device session carries over.

`Flipper MCP.app` contains only the relay. Started without arguments from inside its bundle, the program shows the tray and uses one fixed settings file, which it creates from `config/relay.env.example` when it is missing. The relay runs inside that one process, so quitting the app leaves nothing running.

The tray menu speaks English, German, Turkish, Spanish, French or Arabic. One function, `resolve` in `relay/src/i18n.rs`, decides: the choice saved as `FLIPPER_MCP_LANGUAGE` in the settings file, else the first supported entry in the system's list of preferred languages, else English. The relay itself accepts the key and ignores it, so an unusable value never stops it.

The menu follows Apple's Human Interface Guidelines: the state first, Quit last, and an icon only for the state. On macOS `relay/src/desktop.rs` gives the state a view of its own, because the system dims items that cannot be chosen and since macOS 27 hides menu icons. On Linux the item shows the same state as one sentence.

The About window (`relay/src/about.rs`) exists only on macOS, because the Linux tray comes without a toolkit for windows. It shows the running version and the release notes that `relay/build.rs` took from this version's section of `CHANGELOG.md`. The program contains no other part of the changelog, compares the version of the notes with its own before it shows them, and opens no connection for the window.

The stop gate prevents newly admitted requests. It cannot undo already admitted physical actions or immediately interrupt a native handler occupying the companion worker. A FAP exit or cable loss is not an authenticated success response; the next physical transaction can fail and quarantine the adapter.

## Capability truth

The nine default read-only tools are available only after normal server startup. Twenty-five further retained source definitions can be locally enabled. Hardware readiness is not proven by their existence in the catalog: actual SDK, firmware and peripheral behavior remain release-test obligations.

The optional `marauder_protocol_info` entry is advertised only after a successful real protocol probe. A later failed probe removes it from subsequent lists; there is no `listChanged` notification stream or automatic reconnection probe in this baseline. Reboot/re-attach to probe again. The returned capability list describes Marauder's maintenance protocol, not all radio, GPS, storage or feature-flag support.

`config/capabilities.json` is the planning/coverage artifact, not an executable source of permissions. The registry remains the runtime truth; static checks detect inventory drift. Unimplemented and removed entries are never synthesized into callable MCP tools.
