# Validation record — Flipper MCP 1.0.0

Preparation date: **2026-10-21**. The source archive was modified locally; no board was flashed, no physical tool was executed, no repository was committed/pushed, and no service was deployed or published.

## Executed checks

The final check results and commands are recorded below. A source consistency check is not a compiler, SDK compatibility test, or hardware simulation.

| Check | Outcome |
|---|---|
| `./scripts/test.sh --static` | **PASS** with GCC; repeated with `CC=clang`, also **PASS** |
| Native production C wire codec, GCC and Clang with ASan + UBSan | **PASS: 7,237 assertions per compiler**, including 1,024 deterministic round trips per run; no sanitizer diagnostics |
| 12 Python structural consistency checks | **PASS: 12/12**; includes version inheritance, all 109 inventory entries, source/default-permission counts, config completeness, bounds and absence of legacy executable surfaces |
| Shell syntax for all helpers | **PASS** using `bash -n` |
| Python syntax, TOML parsing and internal Markdown links | **PASS** as part of the structural suite |
| Workflow YAML parsing and version consistency | **PASS**; CI has read-only repository permissions and no publishing/deployment jobs |
| Source hygiene and original attribution | **PASS**: no generated binaries, nested archives, VCS internals, OS metadata or populated config files; original `LICENSE` preserved byte-for-byte |

### Recorded command output

```text
./scripts/test.sh --static
Ran 12 tests
OK
PASS: 7237 codec assertions, including 1024 deterministic round trips
NOTE: --static excludes all Rust, ESP-IDF, FAP SDK, and hardware builds/tests.

CC=clang ./scripts/test.sh --static
Ran 12 tests
OK
PASS: 7237 codec assertions, including 1024 deterministic round trips
NOTE: --static excludes all Rust, ESP-IDF, FAP SDK, and hardware builds/tests.
```

The code/structure checks intentionally distinguish tested C helpers from uncompiled Rust and native SDK code. Test-only tokens are dummy repeated characters, and configuration examples contain unusable placeholders. The source manifest and archive checksum supplied with the deliverable provide integrity checking, not proof of hardware correctness or a comprehensive secret/security audit.

## Local-first CI run — 2026-12-04

GitHub Actions CI was removed and replaced by local gates (`make ci`, `make security`, `make audit`, `.pre-commit-config.yaml`). Executed on macOS arm64 (Apple Silicon) with rustc/cargo 1.92.0 stable via rustup, Apple clang 21, gitleaks 8.30.1, trivy 0.76.2, cargo-audit 0.22.1, actionlint 1.7.12, zizmor 1.33.1, shellcheck 0.12.0 and pre-commit 4.7.0. No board was flashed, and nothing was committed, pushed or published.

| Check | Outcome |
|---|---|
| `make ci`: `cargo fmt --check`, `./scripts/test.sh`, `./scripts/build-relay.sh` | **PASS**: 12/12 structural checks; 7,237 codec assertions; **21/21 Rust tests** (17 core, 4 relay); Clippy with no warnings; relay release build |
| `make security`: gitleaks (git history, redacted), `trivy fs` HIGH/CRITICAL, workflow lint | **PASS**: no leaks; 0 vulnerabilities in `Cargo.lock`; no workflow files remain |
| `make audit`: `cargo audit` + full-severity trivy | **PASS, 0 vulnerabilities**; 10 informational RustSec warnings in ESP-only dependencies: `heapless` 0.8.0 unsound (9, via `esp-idf-svc`/`esp-idf-hal`) and `chrono` unmaintained (via `build-time` ← `esp-idf-sys`) |
| `pre-commit run --all-files` and `--hook-stage pre-push` (scratch clone) | **PASS** for every hook |

The first compile found that `firmware/src/modules/builtin/subghz.rs` did not parse: the removed `subghz_tx_from_file` definition had left three lines behind. Those lines were deleted, and `cargo fmt --all` was applied to the whole workspace for the first time. That run also resolved dependencies and generated `Cargo.lock`, which still needs review before it is committed. ESP Xtensa builds, FAP SDK builds and all hardware gates were **not** run.

## Tests present but not executed

The 2026-12-04 run above executed the host Rust tests. The rest of this section records the original preparation environment.

There are **21 Rust tests**: 17 in `firmware/tests/core.rs` and four in `relay/src/lib.rs`. They cover deterministic permissions, malformed RPCs, notification non-execution, common stop authority, settings rollback, injection/path limits, wire decoding, bounded logs, busy adapters, correlated Marauder diagnostics, relay authentication, request ID preservation, cancellation and connection-generation cleanup. These tests were written, not run.

No Cargo, Rust toolchain, ESP Xtensa toolchain, Flipper SDK or ufbt was available in the preparation environment. Therefore Rust compilation, dependency resolution, Clippy, rustfmt, native ESP builds and FAP SDK builds remain **unverified**. The C compiler tested the shared platform-independent production codec only, not the complete FAP application or its native SDK bindings.

## Release blockers

- Generate and review `Cargo.lock` and ESP managed-component lock files; pin and record toolchain/SDK versions. The declared MSRV and current transitive dependencies have not been validated together.
- Run all host Rust tests and Clippy; format/review with rustfmt; compile the relay, both firmware feature variants, and the companion against a selected SDK.
- Exercise the hardware matrix and failure cases in `docs/BUILD.md`, including actual API/export compatibility, power/memory/stack/flash-partition use, GPIO invariance, file semantics, BLE/native radio lifecycle, TLS validation, WebSocket fragmentation/reconnection/destructor failure, local stop and cable/board/companion loss.
- Implement and verify any additional Marauder commands needed by the project. **61 of the 62 inventoried commands have no MCP executor in this version.**

No source entry is marked hardware-verified. Version **1.0.0** identifies the new source baseline; it is not evidence that the release blockers have passed.
