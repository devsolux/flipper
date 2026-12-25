# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

Bug-fix, dependency and licensing release that also moves to MCP 2026-07-28 and adds a Mac app. The tool list and the default permissions are unchanged. Update the firmware, the companion and the relay together: the UART handshake requires matching versions, and an older relay or board does not speak the new protocol version.

### Added

- `Flipper MCP.app`, the relay as an app for the menu bar, for Macs with Apple silicon or Intel and macOS 11 or later. It creates its settings file `~/Library/Application Support/com.devsolux.flipper/relay.env`, readable only by its owner. The menu names missing settings and has a new item, **Open Settings File**. SoluxHub installs and updates the app from `Flipper-MCP-X.Y.Z-macos-{aarch64,x86_64}.app.tar.gz`; the `.dmg` files are for a download by hand. `make app` builds it locally.
- The command line program for Macs with Intel.
- The tray menu and the app speak English, German, Turkish, Spanish, French and Arabic, the last one from right to left. They follow the system's preferred languages. The new **Language** menu keeps another choice as `FLIPPER_MCP_LANGUAGE` in the settings file. Logs and the command line stay English.

### Changed

- The tray menu follows Apple's Human Interface Guidelines. The state is a short word with a green, yellow or red dot, the address or the reason stands below it in small type, and long texts wrap instead of widening the menu. **Restart** is called **Start** while no relay runs, **Quit** stands alone at the end, and ⌘R, ⌘, and ⌘Q work while the menu is open.
- On a Mac, the icon in the menu bar is one shape that fits light and dark menu bars; it is dimmed while no relay runs. The app has a new, sharp icon in Apple's shape with up to 1024 pixels.
- **Renamed downloads:** the command line archives are now `flipper-mcp-relay-X.Y.Z-macos-aarch64.zip` and `flipper-mcp-relay-X.Y.Z-linux-{x86_64,aarch64}.tar.gz` instead of names with `apple-darwin` and `unknown-linux-musl`.
- Releases: a pushed version tag now publishes the complete, signed release in one step, or nothing. There is no draft to publish by hand any more. A manual start of the workflow is a dry run.
- Releases: Sigstore signs every file and `SHA256SUMS` and checks each bundle right away, also when Apple signed the Mac programs. GitHub attests the files as well.
- Releases: the Apple secrets are now `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`, `APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD`; `APPLE_API_KEY`, `APPLE_API_ISSUER` and `APPLE_API_PRIVATE_KEY` can replace the Apple ID. The names `APPLE_CERTIFICATE_P12_BASE64`, `APPLE_SIGNING_IDENTITY`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID` and `APPLE_API_KEY_P8_BASE64` are gone. With the certificate alone, the Mac programs are signed but not notarized; without it, they are signed without a name. Half a set stops the run.
- Local checks: the full checks run once before a release with the new `make release-check`, and `make release-tag` creates the tag only for the commit that passed. The Git hook only formats, lints and looks for secrets; there is no pre-push hook any more. `make setup` installs it.
- Relay: the error for unusable tokens names the settings concerned.
- **Breaking:** the board and the relay now implement MCP `2026-07-28` and no longer accept `2025-11-25`. Clients that only speak an older version receive an error that names the supported one.
  - `initialize` and `ping` are gone; `server/discover` is new. Every request names its protocol version and client capabilities in `_meta`.
  - The `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` headers are required and must match the body; otherwise the request is rejected with `-32020` before it reaches the device.
  - Results carry `resultType` and the server's identity; discovery and the tool list also carry cache hints. Unknown methods return HTTP 404.
  - The project's own error codes moved out of the range that MCP reserves: stopped `-31000`, device offline `-31001`, device busy `-31002`, outcome unknown `-31003` (previously `-32000` to `-32002`). Errors for unreadable requests have no `id` instead of `null`.
- MCP: `tools/call` now returns rejected argument values as a tool result with `isError: true`, as the specification asks, instead of a JSON-RPC error. Unknown or disabled tools and malformed calls remain JSON-RPC errors.
- `subghz_tx` no longer advertises Linear: its 10-bit key cannot be written as whole hex digits.
- Dependencies: every crate is on the latest release its dependents allow (tokio 1.55, hyper 1.13.1, tracing 0.1.45, embuild 0.33.8, tray-icon 0.29, uuid 1.30 and others), with mypy 2.5, ruff 0.17.8 and cosign v3.1.7. Releases are built with Rust 1.101.0. The board's managed components move to `espressif/esp_websocket_client` 1.9.0 and `espressif/mdns` 1.16.1. The relay tunnel now ignores the WebSocket component's new start-up events, which would otherwise have ended every session, and gives up on a connection attempt after 60 seconds.
- Release notes: `scripts/release/notes.sh` builds them from the version's `CHANGELOG.md` section, with a downloads table, a link to the full changelog and verification commands. A release without a changelog section fails. The published v1.0.0 notes were regenerated with it.
- `make clean` now removes everything builds and tools generate (`target/`, `build/`, `dist/`, `*.elf`/`*.bin`/`*.fap`/`*.map`, Python, lint and coverage caches, OS junk) while leaving installed trees alone. `make clean-all` also removes everything installed for the repository: `.venv`, `.embuild`, ESP managed components, `.ufbt`, generated `sdkconfig`, the Git hook and the launchd audit agent. Both keep source, lock files, local configuration and logs.
- Agent instructions: `AGENTS.md` is the single shared source, and a new `CLAUDE.md` only imports it. `.agents/skills/` holds the one implementation of each portable skill; Claude Code now discovers `dependency-and-runtime-standards` through the relative symlink `.claude/skills/dependency-and-runtime-standards`. The skill also activates for release-workflow action pins and runner labels, and `AGENTS.md` keeps only its always-applicable baselines instead of a second copy of its rules. `.gitignore` excludes personal `CLAUDE.local.md` and `.claude/settings.local.json` files.
- Licensing: the MIT copyright notice is now `Copyright (c) DevSolux (www.devsolux.com)`, without a year. `firmware/`, `relay/` and `flipper-app/` each carry a copy of `LICENSE`, so crate packages and out-of-tree companion builds include the full terms; `pyproject.toml` declares `license = "MIT"`, and the structural check keeps all of this consistent. The README states what the license does not cover.

### Fixed

- `subghz_rx` crashed the Flipper on the first received pulse: the decoder ran inside the capture interrupt and with the wrong arguments. Pulses are now queued and decoded in the worker thread. Short listening times down to 100 ms are honored instead of being raised to one second.
- `subghz_tx` could never transmit: the key was written in a format the firmware rejects, and Princeton also lacked its required pulse length. In addition, the radio preset was loaded after the frequency and reset it. A frequency that the region settings forbid is now an error.
- `ble_hid_type` and `ble_hid_press` sent Ctrl, Shift, Alt and GUI as ordinary keys instead of modifiers. The advertised left and right variants (`LCTRL`, `RALT`, …) were rejected. A combination with two ordinary keys is now an error instead of silently dropping one.
- `ibutton_read_and_save` and `rfid_read_and_save` reported success when saving the file failed.
- `ir_tx_raw` no longer depends on floating-point `sscanf`, which the Flipper firmware's C library does not provide.
- `system_power_info` reported the 5 V output as `usb_connected`; it now measures USB power.
- The companion's log view repeated the board's whole log every five seconds.
- The board never reconnected to WiFi after losing the access point.
- Relay: a board that disappeared without closing its connection stayed "connected" and blocked its own reconnection. The relay now drops a device after 60 seconds of silence.
- The board's relay reconnect delay stayed at 60 seconds after the first few disconnects; a working session now resets it to 2 seconds.
- The relay rejects device IDs with a leading or trailing `-`, which no board can use.
- Relay tray: a quit request from macOS, for example at logout, ended the process at once. It now lets the admitted request finish like **Quit** does.
- `scripts/release/build-relay.sh` failed with macOS's bash 3.2 when `FEATURES` was not set.
- `LICENSE` again includes `Copyright (c) 2026 Rooster Coop LLC`, the notice of the upstream [flipper-mcp](https://github.com/roostercoopllc/flipper-mcp) project. The 1.0.0 source and release archives omitted it.

## 1.0.0 — 2026-12-11

Flipper MCP's first release: a fresh, breaking source baseline with no legacy migration or compatibility aliases.

### Added

- Desktop tray for the relay (cargo feature `tray`, `--tray`): a status line, **Restart** and **Quit**, using `assets/flipper.png` as its icon and `com.devsolux.flipper` as its tray ID. It is a menu-bar item without a Dock icon on macOS and uses the pure-Rust StatusNotifierItem backend on Linux (no GTK). `make tray` runs it.
- Relay lifecycle (`relay/src/service.rs`), shared by the tray and the headless server. Restart (tray, or `SIGHUP`) re-reads settings and validates them before stopping the running relay, so invalid settings keep it running. Stop (tray, `SIGINT`, `SIGTERM`) refuses new requests and device sessions, lets the admitted request finish, then closes the tunnel; nothing is cancelled early or retried.
- `--env-file PATH`: relay settings from a private (`chmod 600`) `KEY=VALUE` file, re-read on every restart. Errors name keys and line numbers, never values. Also `--help` and `--version`.
- `make clean` (release archives, build output, tool caches) and `make clean-all` (plus `.venv`, ESP-IDF `.embuild`, local `.ufbt` and generated `sdkconfig`). Neither touches lock files, local configuration, git hooks or the audit agent.
- Product identity: name `Flipper MCP`, identifier `com.devsolux.flipper` (relay `APP_ID`, macOS codesign identifier, launchd audit label `com.devsolux.flipper.audit`) and the project icon `assets/flipper.png`, all enforced by the structural check.
- Release workflow `.github/workflows/release.yml` (tag/`workflow_dispatch` only). It builds locked static musl relay binaries for x86_64/aarch64 Linux on Ubuntu 24.04 LTS (`ubuntu-24.04`, `ubuntu-24.04-arm`) and an aarch64 macOS binary with the tray on `macos-26`. The macOS build is codesigned and notarized when the `APPLE_*` secrets are set; otherwise it falls back to Sigstore cosign keyless (`sigstore/cosign-installer`). The workflow writes cosign-signed `SHA256SUMS` and creates a draft release. Actions are SHA-pinned to their latest releases; actionlint and zizmor (`auditor` persona, online audits) are clean.
- Local-first CI: `make ci`, `make security`, `make audit`, `pre-commit`/`pre-push` hooks and an optional launchd weekly audit. GitHub Actions runs no tests or scans.
- An optional, separate-MCU Marauder `protocolinfo` adapter and an explicit complete inventory of 62 upstream commands, 61 of them still unimplemented.
- The `dependency-and-runtime-standards` agent skill and its `AGENTS.md` summary.

### Changed

- Centralized workspace version 1.0.0 and aligned companion metadata and handshake. Titles say "Flipper MCP" without a version suffix.
- Preserved the native ESP32-S2 server, native Flipper companion, and optional single-device relay architecture.
- Made authentication, local tool permissions, argument/path validation and runtime stop authority deterministic and fail-closed.
- Reworked the custom UART framing to include positive correlation IDs, strict percent encoding, partial-line preservation, overflow rejection and timeout quarantine.
- Rebuilt relay request ownership around one in-flight request, unique internal IDs, per-connection generations, cancellation guards and bounded I/O.
- Made configuration complete, atomic and locally provisioned; runtime changes require a reboot before service resumes.
- Tightened file, GPIO, BLE and RF operation validation; removed the false-success saved-file Sub-GHz transmit from the catalog.
- Rust baseline: stable 1.100.1+, edition 2024, `rust-version = "1.100"`, resolver 3, workspace cargo lint `unused_dependencies`; strict Clippy (`-D warnings`, all targets, with and without `tray`) in `scripts/test.sh`.
- Dependencies: axum 0.8, esp-idf-svc 0.54 (esp-idf-hal 0.48, esp-idf-sys 0.39), embuild 0.33; `log` is ESP-only and `str::trim_prefix` is used. The tray adds `tray-icon` 0.28, `winit` 0.30 and `png` 0.18, all optional.
- Python helpers: 3.12+ baseline, `pyproject.toml` with ruff and strict mypy via uv (`make py-lint`).
- The structural check allows only job-scoped `contents`/`id-token` write permissions and requires SHA-pinned actions, a concurrency group, draft-only releases and Ubuntu 24.04 runner labels. It rejects CI triggers, Dependabot and cloud publishing.

### Removed

C2 workspaces and radio command bridge, four misleading building-management wrappers, spoofed device identities, fake process listing, arbitrary command/pseudo-C registration, dynamic tool discovery/templates, legacy SSE, stale AP/RPC documentation, unmaintained infrastructure templates, automatic publishing and remote installation/deployment scripts, and the actionlint runner-label override (no longer needed on Ubuntu 24.04).

### Fixed

- Edition 2024 tail-expression drop order: the relay's `proxy` borrows the reply receiver so `PendingGuard` quarantines a timed-out tunnel before the channel closes.
- Release signing: `scripts/release/sign.sh` retries each cosign signature up to four times with backoff. The first v1.0.0 runs failed when Sigstore's Rekor log answered HTTP 500 after cosign's own two attempts.
- Lockfile security: serde_json 1.0.154 → 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659) and the yanked serde 1.0.229 → 1.0.230.
- `firmware/src/modules/builtin/subghz.rs` did not parse: the removed `subghz_tx_from_file` definition had left three lines behind.
- The relay stopped only on Ctrl-C and never closed the device tunnel itself; the WebSocket task simply died with the process. It now also stops on `SIGTERM` and closes the tunnel explicitly once the admitted request has finished.

### Verification

Native C production-codec tests, Rust core/relay/tray regression tests, structural consistency checks and the local CI/security gates. ESP-IDF/Xtensa builds, FAP SDK builds and physical-device tests remain release blockers; see `VALIDATION.md`.
