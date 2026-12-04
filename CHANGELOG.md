# Changelog

## Unreleased

### Changed

- CI is local-first: removed the GitHub Actions source-check workflow and added `make ci`, `make security`, `make audit`, `pre-commit`/`pre-push` hooks and an optional launchd weekly audit. The structural check now rejects CI-only workflows, Dependabot and non-release workflow triggers.
- Applied `cargo fmt --all` to the workspace (formatting only).
- Rust baseline: stable 1.100.1+, edition 2024, `rust-version = "1.100"`, resolver 3, workspace cargo lint `unused_dependencies`; strict Clippy (`-D warnings`, all targets) in `scripts/test.sh`. Version constraints normalized (`subtle = "2"`).
- Upgraded axum 0.7 → 0.8, esp-idf-svc 0.51 → 0.54 (esp-idf-hal 0.48, esp-idf-sys 0.39) and embuild 0.32 → 0.33, and migrated the call sites. Removed the unused direct `esp-idf-hal` dependency, made `log` an ESP-only dependency, and adopted `str::trim_prefix`.
- Python helpers: 3.12+ baseline, `pyproject.toml` with ruff and strict mypy via uv (`make py-lint`, part of `make ci` and the pre-commit hook), type annotations, and `Path.walk` pruning of generated trees in the structural checks.
- Added the `dependency-and-runtime-standards` agent skill and an `AGENTS.md` summary of it.
- Release workflow `.github/workflows/release-artifacts.yml` (tag/`workflow_dispatch` only). It builds locked static musl relay binaries for x86_64/aarch64 Linux and an aarch64 macOS binary on the newest runner images. It codesigns and notarizes the macOS build when the `APPLE_*` secrets are set, otherwise falls back to Sigstore cosign keyless (`sigstore/cosign-installer`). It writes cosign-signed `SHA256SUMS` and creates a draft release. Actions are SHA-pinned to their latest releases; actionlint and zizmor (`auditor` persona, online audits) are clean.
- The structural check now allows only job-scoped `contents`/`id-token` write permissions and requires SHA-pinned actions, a concurrency group and draft-only releases. It still rejects CI triggers, Dependabot and cloud publishing.

### Fixed

- Edition 2024 tail-expression drop order: the relay's `proxy` now borrows the reply receiver so `PendingGuard` quarantines a timed-out tunnel before the channel closes.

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
