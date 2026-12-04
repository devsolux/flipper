# Flipper MCP — 1.0.0

A fresh source baseline for a **native Rust MCP server on the ESP32-S2 WiFi board**, a matching **Flipper Zero companion FAP**, and an optional authenticated, single-device relay. This is not a host-side replacement for the on-device server.

> **Release status:** source revision **1.0.0**, not a hardware-validated binary release. The C wire-codec sanitizer tests and structural checks were executed. Rust tests, Xtensa/ESP-IDF builds, FAP SDK builds, and physical-device tests were **not** executed in the preparation environment. See [VALIDATION.md](VALIDATION.md) before building or flashing.

## What is actually supported in source

| Surface | 1.0.0 status |
|---|---|
| Flipper built-in definitions | **34** retained across nine modules; hardware verification is pending |
| Default permission set | **9** read-only tools; the other **25** require an exact local allowlist |
| Misleading/unsafe/legacy definitions | **12 removed**, not hidden behind aliases |
| Saved-file Sub-GHz transmit | **1 blocked/unimplemented** source definition removed from the executable catalog because its native handler did not start radio TX |
| ESP32 Marauder | **62 commands inventoried**; only the optional `protocolinfo` adapter is implemented in source; the other **61 are not implemented** |
| MCP | Stateless, authenticated Streamable HTTP, protocol `2025-11-25`; no legacy SSE |

**This version does not claim complete Marauder tool support.** The full, machine-readable [capability inventory](config/capabilities.json) and [coverage matrix](docs/TOOL_COVERAGE.md) distinguish source implementation, removal, and pending work. A command in an upstream CLI is not automatically an MCP tool.

## Architecture

```text
Trusted MCP client -- Bearer HTTP on isolated LAN --> ESP32-S2 Rust server
                                                        |
                                              correlated custom UART
                                                        |
                                                Flipper companion FAP
                                                        |
                                                 native Flipper APIs

Remote client -- HTTPS + client token --> optional relay (one device)
                                           ^
                                           | authenticated outbound WSS
                                           +---------------- ESP32-S2

Optional, separate Marauder MCU <-- UART1 --> ESP32-S2 diagnostics adapter
```

The companion uses a **versioned custom protocol**, not the stock Flipper CLI. Install matching 1.0.0 source builds on both sides. The firmware waits for the companion's handshake before sending UART traffic. The Flipper UART link uses ESP32-S2 **GPIO43 TX / GPIO44 RX at 115200**. The optional Marauder UART uses **GPIO1 TX / GPIO2 RX**, subject to actual board routing and electrical validation.

Marauder firmware and this server are not combined into one firmware image. BLE commands retained in this project run on the **Flipper**, not the ESP32-S2. A separate Marauder board needs its own suitable radio capabilities.

## Local configuration

1. Build the matching firmware and FAP following [the build guide](docs/BUILD.md). Do not treat an unbuilt source archive as a flashable release.
2. Generate a token with `python3 scripts/new-token.py`. Copy [the configuration example](config/config.example.txt) to `/ext/apps_data/flipper_mcp/config.txt` on the Flipper SD card, replace the placeholders, and keep all seven keys.
3. Launch the companion, load the SD configuration, and reboot the board after a successful configuration acknowledgement. Firmware configuration is persisted atomically as one NVS record; existing runtime configuration is disabled until reboot.
4. Start with `allowed_tools=` empty. Only the nine read-only definitions are then advertised. Enable additional specific tools locally only for authorized hardware and targets.

The managed file directory is `/ext/apps_data/flipper_mcp/files`. Paths outside it, traversal, whitespace, and noncanonical names are rejected. Storage transfer is deliberately **bounded text**, not a general binary-file protocol.

The board's HTTP endpoint is `http://DEVICE_IP:8080/mcp`. It is **plaintext**, even with a bearer token: use an isolated, trusted LAN. Remote access must terminate TLS at a correctly configured reverse proxy, with the relay bound to loopback by default. See [security](SECURITY.md) and [protocol details](docs/PROTOCOL.md).

## Build and verify

```bash
# Python 3.12+ and a C compiler with ASan/UBSan support:
./scripts/test.sh --static

# On Rust stable 1.100.1+ (edition 2024); no hardware access:
./scripts/test.sh
./scripts/build-relay.sh

# On a configured ESP Rust/ESP-IDF toolchain; build only:
./scripts/build.sh
# Optional separate-MCU diagnostic adapter:
./scripts/build.sh --marauder
```

CI runs locally, not on GitHub Actions: `make ci` (rustfmt check, full tests, relay build) and `make security` (gitleaks, trivy, workflow linters). `make hooks-install` wires them into `pre-commit`/`pre-push` git hooks. Tagged releases build and sign the relay (Apple notarization or cosign) as a draft release; see [the build guide](docs/BUILD.md#local-ci-and-security-gates).

No script installs toolchains, downloads prebuilt firmware, flashes automatically, publishes artifacts, or deploys infrastructure. The explicit flash helper requires both an existing ELF and a serial-port argument. `Cargo.lock` and `uv.lock` come from `cargo generate-lockfile` / `uv lock` and are reviewed before committing. The ESP managed-component lock file only appears after the first ESP build and must be reviewed then.

## Project map

- [`firmware/`](firmware/): deterministic policy, fixed registry, MCP core, UART protocol, ESP transport and optional Marauder probe.
- [`flipper-app/`](flipper-app/): native Flipper FAP and shared, host-tested C wire codec.
- [`relay/`](relay/): single-device authenticated HTTP-to-WebSocket relay with bounded, correlated requests.
- [`tests/`](tests/), [`firmware/tests/`](firmware/tests/): native codec and Rust regression tests.
- [`docs/`](docs/): architecture, protocol, build instructions, complete coverage and primary-source references.

## Release notes

See [CHANGELOG.md](CHANGELOG.md), [UPDATE_REPORT.md](UPDATE_REPORT.md), and [VALIDATION.md](VALIDATION.md). This is intentionally a fresh baseline: no migration layer, old API aliases, pseudo-C tool registration, dynamic SD-card tool execution, C2 components, identity spoofing, or legacy deployment scaffolding is retained.

The original [MIT license](LICENSE) and attribution are preserved. Use only with authorization over the hardware, radio environment, files, and connected devices involved.
