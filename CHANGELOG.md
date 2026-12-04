# Changelog

## Unreleased

### Changed

- CI is local-first: removed the GitHub Actions source-check workflow and added `make ci`, `make security`, `make audit`, `pre-commit`/`pre-push` hooks and an optional launchd weekly audit. The structural check now rejects CI-only workflows, Dependabot and non-release workflow triggers.
- Applied `cargo fmt --all` to the workspace (formatting only).

### Fixed

- `firmware/src/modules/builtin/subghz.rs` did not parse: the removed `subghz_tx_from_file` definition had left three lines behind. Host Rust tests now compile and pass.

## 1.0.0 — 2026-10-21

Fresh, breaking source baseline; no legacy migration or compatibility aliases.

### Changed

- Centralized workspace version 1.0.0 and aligned companion metadata/handshake.
- Preserved the native ESP32-S2 server, native Flipper companion, and optional single-device relay architecture.
- Made authentication, local tool permissions, argument/path validation and runtime stop authority deterministic and fail-closed.
- Reworked the custom UART framing to include positive correlation IDs, strict percent encoding, partial-line preservation, overflow rejection and timeout quarantine.
- Rebuilt relay request ownership around one in-flight request, unique internal IDs, per-connection generations, cancellation guards and bounded I/O.
- Made configuration complete, atomic and locally provisioned; runtime changes require reboot before service resumes.
- Tightened file, GPIO, BLE and RF operation validation; removed false-success saved-file Sub-GHz transmit from the catalog.
- Added an optional, separate-MCU Marauder `protocolinfo` adapter and an explicit complete inventory of 62 upstream commands, with 61 still unimplemented.

### Removed

C2 workspaces and radio command bridge, four misleading building-management wrappers, spoofed device identities, fake process listing, arbitrary command/pseudo-C registration, dynamic tool discovery/templates, legacy SSE, stale AP/RPC documentation, unmaintained infrastructure templates, automatic publishing and remote installation/deployment scripts.

### Verification

Added native C production-codec tests, Rust core/relay regression tests, structural consistency checks, and non-deploying CI. Only the structural/shell/Python checks and native C sanitizer tests were executed during preparation. Rust/ESP/FAP builds and physical-device tests remain release blockers; see `VALIDATION.md`.
