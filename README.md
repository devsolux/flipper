<p align="center">
  <img src="assets/flipper.png" alt="Flipper MCP icon" width="128" height="128">
</p>

<h1 align="center">Flipper MCP</h1>

<p align="center">
  A native Rust <strong>Model Context Protocol</strong> server for the Flipper Zero ESP32-S2 WiFi board,<br>
  a matching Flipper companion app, and an optional authenticated relay with a desktop tray.
</p>

<p align="center">
  <img alt="Version 1.0.0" src="https://img.shields.io/badge/version-1.0.0-f39c12">
  <img alt="Rust 1.100+, edition 2024" src="https://img.shields.io/badge/rust-1.100%2B%20%C2%B7%202024-b7410e">
  <img alt="MCP protocol 2026-07-28" src="https://img.shields.io/badge/MCP-2026--07--28-4c6ef5">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-2f9e44"></a>
</p>

---

> [!IMPORTANT]
> **Flipper MCP 1.0.0 is not validated on hardware.** The release contains the relay and its Mac app; you build the firmware and the companion from the source. Structural checks, the C wire-codec sanitizer tests, the Rust host tests and Clippy pass locally, and the firmware and the companion compile. Physical-device tests have **not** been run. Read [VALIDATION.md](VALIDATION.md) before building or flashing.

## Overview

Flipper MCP lets a trusted MCP client operate a Flipper Zero through a fixed, deterministic tool registry. The server runs **on the ESP32-S2 WiFi board itself**; it is not a host-side replacement.

| Component | Path | Role |
|---|---|---|
| **Firmware** | [`firmware/`](firmware/) | Rust MCP server on the ESP32-S2: fixed registry, deterministic policy, bearer authentication, correlated UART client, optional WSS tunnel |
| **Companion** | [`flipper-app/`](flipper-app/) | Native Flipper FAP: local SD provisioning, versioned UART protocol, native Flipper API handlers |
| **Relay** | [`relay/`](relay/) | Optional single-device HTTPS-to-WebSocket relay for remote clients; forwards authenticated envelopes and never interprets tools |
| **Desktop tray** | [`relay/src/tray.rs`](relay/src/tray.rs) | Optional relay front end for the menu bar (macOS) or system tray (Linux): status, **Start**/**Restart**, settings, language and **Quit** |
| **Mac app** | [`relay/src/app.rs`](relay/src/app.rs) | `Flipper MCP.app`: the relay with its tray as an app for the menu bar |

## Capabilities

| Surface | Status |
|---|---|
| Flipper built-in tools | **34** implemented in source across nine modules; hardware verification pending |
| Default permission set | **9** read-only tools; the other **25** require an exact local allowlist |
| Removed definitions | **12** misleading, unsafe or legacy definitions removed (no hidden aliases) |
| Saved-file Sub-GHz transmit | **Not implemented**; removed from the executable catalog |
| ESP32 Marauder | **62** commands inventoried; only the optional `protocolinfo` adapter is implemented, the other **61** are not |
| MCP transport | Stateless, authenticated Streamable HTTP, protocol `2026-07-28` only; no SSE. Clients limited to `2025-11-25` or older cannot connect |

All radio, emulation, HID, configuration and storage-mutation tools are **disabled by default**. The machine-readable [capability inventory](config/capabilities.json) and the [coverage matrix](docs/TOOL_COVERAGE.md) separate source implementation, removal and pending work. A command in an upstream CLI is not automatically an MCP tool.

## Architecture

```text
Trusted MCP client -- Bearer HTTP on isolated LAN --> ESP32-S2 Rust server
                                                        |
                                              correlated custom UART
                                                        |
                                                Flipper companion FAP
                                                        |
                                                 native Flipper APIs

Remote client -- HTTPS + client token --> optional relay (one device, desktop tray optional)
                                           ^
                                           | authenticated outbound WSS
                                           +---------------- ESP32-S2

Optional, separate Marauder MCU <-- UART1 --> ESP32-S2 diagnostics adapter
```

- The companion speaks a **versioned custom protocol**, not the stock Flipper CLI. Build both sides from the same source; the firmware waits for the companion's `PING|1.0.0` handshake before sending UART traffic.
- Flipper UART: ESP32-S2 **GPIO43 TX / GPIO44 RX at 115200**. Optional Marauder UART: **GPIO1 TX / GPIO2 RX**, subject to board routing and electrical validation.
- One outstanding transaction per physical adapter. A timeout means an **unknown outcome**; nothing is retried automatically.
- Marauder is a separate MCU and firmware. BLE tools in this project run on the **Flipper**, not on the ESP32-S2.

See [architecture](docs/ARCHITECTURE.md) and [protocol contracts](docs/PROTOCOL.md) for the full design.

## Quick start

### 1. Requirements

| Purpose | Tools |
|---|---|
| Host checks and relay | Rust stable **1.100.1+**, Python **3.12+**, [`uv`](https://docs.astral.sh/uv/), `shellcheck`, a C compiler with ASan/UBSan |
| Firmware | Espressif `esp` Xtensa Rust toolchain, `ldproxy`, ESP-IDF **v5.5.7** prerequisites |
| Companion | Official Flipper firmware SDK with `ufbt`/FBT |
| Git hook and release checks | `pre-commit`, `gitleaks`, `actionlint`, `zizmor`, `trivy`, `cargo-audit`, `gh`, `jq` |

No script installs toolchains, downloads prebuilt firmware or flashes automatically.

### 2. Verify and build

```bash
make setup                       # once per clone: Python tools and the Git hook
./scripts/test.sh                # structural + C sanitizer tests, Rust tests, Clippy
./scripts/build-relay.sh         # relay
./scripts/build.sh               # ESP32-S2 firmware (build only)
./scripts/build.sh --marauder    # with the optional separate-MCU adapter
```

Build the companion from `flipper-app/` with your recorded SDK revision (normally `ufbt`). Details and release gates are in [the build guide](docs/BUILD.md).

### 3. Provision the board

1. Generate a token: `python3 scripts/new-token.py`.
2. Copy [the configuration example](config/config.example.txt) to `/ext/apps_data/flipper_mcp/config.txt` on the Flipper SD card, replace every placeholder and keep all seven keys.
3. Launch the companion, load the configuration, then reboot the board after the configuration is acknowledged.
4. Start with `allowed_tools=` empty: only the nine read-only tools are advertised. Enable further tools by exact name, and only for hardware and targets you are authorized to use.

The board serves `http://DEVICE_IP:8080/mcp`. This is **plaintext HTTP** even with a bearer token: use it only on an isolated, trusted LAN. The managed file root is `/ext/apps_data/flipper_mcp/files`; paths outside it are rejected.

## Relay and desktop tray

The relay gives remote clients one authenticated path to one board. It binds to loopback by default and belongs behind a TLS reverse proxy.

```bash
cp config/relay.env.example config/relay.env && chmod 600 config/relay.env   # then fill in the tokens
make tray                                                                     # relay with desktop tray
./scripts/build-relay.sh && target/release/flipper-mcp-relay --env-file config/relay.env   # headless
```

| Action | Tray | Headless | Behavior |
|---|---|---|---|
| **Restart** | menu item | `SIGHUP` | Re-reads the settings file and validates it **before** touching the running relay. Invalid settings keep the current relay running. |
| **Quit / stop** | menu item | `SIGINT`, `SIGTERM` | Refuses new requests and device sessions, lets the admitted request finish, then closes the tunnel. Nothing is cancelled early or retried. |

The settings file must be private (`chmod 600`) and uses the literal `KEY=VALUE` format of [`config/relay.env.example`](config/relay.env.example); without `--env-file` the relay reads the same keys from its environment. The tray is the cargo feature `tray` (menu bar on macOS, StatusNotifierItem on Linux, no GTK). The macOS release programs include it as `flipper-mcp-relay --tray`, while the static Linux release programs are headless.

### Mac app

`Flipper MCP.app` is the same relay for Macs with Apple silicon or Intel and macOS 11 or later. It lives in the menu bar and has no Dock icon. Its only window is **About Flipper MCP**, which shows the version and what is new in it.

1. Download the disk image for your Mac from the [release page](https://github.com/devsolux/flipper/releases) and drag the app into **Applications**.
2. Open it. The first start creates `~/Library/Application Support/com.devsolux.flipper/relay.env`, readable only by you.
3. Choose **Open Settings File** in the menu, replace the placeholder tokens and save. Until then, the top of the menu names what is missing.
4. Choose **Start**. The menu now shows a green dot and the address of the running relay, and the item is called **Restart**. While no relay runs, the icon in the menu bar is dimmed.

The menu speaks English, German, Turkish, Spanish, French and Arabic. It follows your system until you choose a language in the **Language** menu; **Automatic** follows the system again.

To update, choose **Quit**, download the new disk image and replace the app. The settings file stays. An update replaces the relay, never the firmware on the board. The command line program for macOS and Linux is on the same page.

The app does not look for new versions itself. SoluxHub, DevSolux's own app for installing and updating, does both for it, but is not available to the public yet.

## Make targets

| Target | Purpose |
|---|---|
| `make setup` | Once per clone: install the Python tools and the Git hook. The hook formats and lints the changed files and looks for secrets before each commit |
| `make ci` | Formatting, linters, type checks, structural and C sanitizer tests, Rust tests and Clippy (with and without `tray`), relay build |
| `make security` | `gitleaks` over the Git history, `trivy fs`, `actionlint` and `zizmor` on the release workflow |
| `make audit` | Known vulnerabilities in the lock files, and a list of outdated dependencies and actions |
| `make release-check` | Once before a release: `ci`, `security`, `audit`, and version, changelog and release script tests |
| `make release-tag` | Create the version tag, only for the commit that passed `make release-check` |
| `make tray` | Run the relay with its desktop tray using `RELAY_ENV` (default `config/relay.env`) |
| `make app` | Build `Flipper MCP.app`, pack it in `dist/` and check the packages; signed without a name. `TARGET=macos-x86_64` builds for Intel |
| `make clean` | Remove everything builds and tools generate: `target/`, `build/`, `dist/`, firmware/FAP artifacts (`*.elf`, `*.bin`, `*.fap`, `*.map`), Python and lint caches, OS junk |
| `make clean-all` | `make clean`, plus everything installed for this repository: `.venv`, ESP-IDF (`.embuild`), ESP managed components, Flipper SDK (`.ufbt`), generated `sdkconfig`, the Git hook and the launchd audit agent |

Both keep source, lock files, local configuration (`config/config.txt`, `config/relay.env`, `.env`) and logs. Shared per-user toolchains (rustup, the `esp` toolchain, `~/.cargo`, the uv cache) are never touched.

## Releases

GitHub Actions only makes releases. All tests and scans run locally, once before a release and not for every commit or push. A pushed tag `v1.2.3` starts the [release workflow](.github/workflows/release.yml), which

- builds the Mac app and the command line program for macOS and Linux, each on `x86_64` and `aarch64`;
- signs the Mac programs with the Developer ID and has Apple notarize them, as far as the secrets allow;
- signs every file and the list `SHA256SUMS` with Sigstore cosign;
- publishes the complete release in one step, or nothing at all.

Release notes come from the version's section in [CHANGELOG.md](CHANGELOG.md), and so do the notes in the About window of the Mac app. Firmware and the companion are not part of a release. See [Releases](docs/BUILD.md#releases) for the files, the steps and how to check a download.

## Security

- Local provisioning, bearer authentication, `Origin` rejection, exact opt-in tool names, argument bounds and the file sandbox are mandatory.
- Credentials never belong in logs, errors, URLs, test fixtures, tool results or version control.
- The allowlist is not a spectrum or target-permission database: authorization for each device and target remains the operator's responsibility.

Read [SECURITY.md](SECURITY.md) before deploying.

## Project layout

```text
assets/          project icon (README, desktop tray)
config/          capability inventory, board and relay configuration examples
docs/            architecture, protocol, build and release gates, tool coverage, sources
firmware/        ESP32-S2 Rust MCP server
flipper-app/     Flipper companion FAP and the shared, host-tested C wire codec
relay/           single-device relay, lifecycle service and desktop tray
scripts/         build, test, provisioning and release helpers
tests/           native C codec tests and release tests (Rust tests live beside their crates)
```

## Documentation

[Architecture](docs/ARCHITECTURE.md) · [Protocol](docs/PROTOCOL.md) · [Build and release](docs/BUILD.md) · [Tool coverage](docs/TOOL_COVERAGE.md) · [Sources](docs/SOURCES.md) · [Security](SECURITY.md) · [Validation](VALIDATION.md) · [Changelog](CHANGELOG.md) · [Contributor guide](AGENTS.md)

## License

[MIT](LICENSE), Copyright (c) DevSolux (www.devsolux.com). Flipper MCP derives from [flipper-mcp](https://github.com/roostercoopllc/flipper-mcp) by Rooster Coop LLC, also under MIT, and `LICENSE` keeps that copyright notice. Include the complete file with every copy or binary you distribute; `firmware/`, `relay/` and `flipper-app/` each carry an identical copy.

The license covers the software and its documentation. It does not cover the images in `assets/` (Flipper Devices' dolphin artwork, and icons made from it), Flipper names and trademarks, or third-party dependencies, which keep their own terms.

Use Flipper MCP only with authorization over the hardware, radio environment, files and connected devices involved.
