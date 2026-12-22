# Flipper MCP — implementation report

The native ESP32-S2 Rust server, matching native Flipper FAP, and optional single-device Rust relay are retained. Version declarations now use **1.0.1**. Legacy aliases, dynamic execution surfaces, misleading functionality, unused workspaces and deployment scaffolding are removed rather than migrated.

**Coverage is explicit:** 34 Flipper definitions retained in source, nine read-only by default and 25 requiring local opt-in. Of the original 47 definitions, 12 are removed and one additional saved-file Sub-GHz transmit operation is unimplemented and excluded. All 62 Marauder commands are tracked; only one optional diagnostic adapter is implemented in source, and **61 remain unimplemented**. No physical operation is marked hardware-verified.

## Main changes

| Area | Relevant files | Change |
|---|---|---|
| Release identity | `Cargo.toml`, crate manifests, `application.fam`, wire codec | Central workspace version and matching companion metadata/handshake; no compatibility migration |
| Deterministic authority | `firmware/src/security.rs`, `modules/registry.rs`, `mcp/server.rs` | Bearer validation, default read-only policy, exact tool opt-in, unknown argument rejection, path/range/duration bounds, shared stop gate |
| HTTP | `firmware/src/mcp/transport/streamable.rs` | Authenticated stateless MCP request/response; origin rejection, bounded bodies, no legacy SSE or unauthenticated health surface |
| UART | `firmware/src/uart/`, `flipper-app/wire_codec.h` | Correlation IDs, bounded frames, percent encoding, partial-line preservation, stale-reply handling and timeout quarantine |
| Native companion | `flipper-app/flipper_mcp.c` | Matching protocol, local SD provisioning, checked bounded text storage, GPIO read without mode mutation, bounded native operations and ordered teardown |
| Settings | `firmware/src/config/`, `config/config.example.txt` | Complete seven-field provisioning; candidate validation before single-record persistence; runtime changes disable service until reboot |
| Relay | `relay/src/lib.rs`, `relay/src/service.rs`, `relay/src/main.rs` | Distinct remote-client/device credentials, loopback default, single-flight ownership, per-connection generations, unique correlation and cancellation cleanup; private settings file, graceful stop and validated restart |
| Desktop tray | `relay/src/tray.rs`, `assets/flipper.png` | Optional `tray` feature: status line, Restart and Quit, project icon, identifier `com.devsolux.flipper`; headless server builds are unchanged |
| Embedded networking | `firmware/src/tunnel/`, `firmware/src/wifi/`, SDK/Cargo configuration | Truthful identity, verified-WSS configuration, SDK-managed heartbeat, station-only WiFi, managed-component metadata |
| Marauder | `firmware/src/marauder.rs`, `config/capabilities.json` | Optional second-MCU protocol probe with no raw-command fallback; full inventory and explicit gaps |
| Tests and tooling | `tests/`, `firmware/tests/`, relay unit tests, `scripts/`, `Makefile` | Native codec sanitizer tests, 29 Rust regression tests (27 without the `tray` feature), 14 structural checks, local-first CI, `make clean`/`make clean-all` and explicit build/flash separation |
| Documentation | `README.md`, `AGENTS.md`, `SECURITY.md`, `docs/` | Replaced stale architecture/setup claims with actual responsibility boundaries, contracts, constraints and release gates |

## Corrected findings from the earlier inventory

The uploaded application executes native Flipper SDK calls through a custom FAP UART protocol. It is **not** a stock-Flipper-CLI integration, so adding more CLI-looking strings is not sufficient to add functionality.

`subghz_tx_from_file` started a file encoder worker but did not start asynchronous radio transmission. Its apparent success was therefore misleading. It is removed from the executable catalog and recorded as unimplemented, not “fixed” by an unverified transmitter rewrite.

`system_ps` returned memory information rather than a real process list. It is removed. Four building-management-named tools mapped to RF C2 actions; those wrappers and all five C2 tool definitions are removed. The two generic administrative execution/registration tools are also removed.

Marauder firmware cannot simply be installed alongside the server image on the same ESP32-S2 MCU. The added diagnostic adapter therefore targets a separately wired MCU. It does not interpret a maintenance capability response as a complete WiFi/BLE/GPS capability matrix.

## Removed legacy

Removed C2 agent/client/shared workspaces, spoofed vendor/building identities, pseudo-C tool registration, generic remote command execution, dynamic SD-card app/config tool loading, legacy SSE, the redundant WiFi manager wrapper, unmaintained cloud/container/Kubernetes/bootstrap templates, automatic release/cloud publishing jobs, remote installer/release scripts and outdated documentation. The project remains under the MIT license; [LICENSE](LICENSE) carries the DevSolux notice and the upstream Rooster Coop LLC notice.

See [the per-file change list](docs/CHANGED_FILES.md) for the archive comparison.

## Verification and limitations

See [VALIDATION.md](VALIDATION.md) for the exact executed checks. Host structural/shell/Python checks, C production-codec sanitizer tests, Rust host tests, Clippy and rustfmt run in `make ci`. ESP32 builds, FAP SDK builds and physical-device tests were **not** run because the required toolchains/SDKs were unavailable.

Important release blockers remain: generate/review dependency locks; compile against a pinned Flipper SDK; build both ESP feature variants; test actual WiFi/TLS/WebSocket recovery and native SDK behavior; measure resource/partition limits; and validate each enabled tool on authorized hardware. The SDK WebSocket destructor's failure behavior and fragmented-message handling need explicit embedded fault-injection tests.

The board HTTP endpoint is plaintext and requires an isolated trusted LAN. SD/NVS credentials are not encrypted by this application. Local allowlisting is not per-target authorization. An already admitted native action cannot be undone by a local stop, and timeout/disconnection can leave an uncertain outcome. There is no automatic retry of such actions.

**Completion boundary:** this delivers the cleaned, hardened 1.0.0 source baseline and a complete inventory. It does **not** deliver complete Marauder execution support, a proven production-ready release, or compiled/flash-tested firmware.
