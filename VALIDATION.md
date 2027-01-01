# Validation record — Flipper MCP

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
| Source hygiene and original attribution | **PASS**: no generated binaries, nested archives, VCS internals, OS metadata or populated config files; original `LICENSE` preserved byte-for-byte. **Corrected 2026-12-22:** the license terms were preserved, but the upstream copyright line had been replaced; see [MIT licensing](#mit-licensing--2026-12-22) |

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

## Dependency and runtime upgrade — 2026-12-04

The build artifacts and lockfiles were purged and re-resolved under the new baseline: rustc/cargo **1.100.1**, edition 2024, `rust-version = "1.100"`, resolver 3, cargo `unused_dependencies` lint, Python 3.12 (uv 0.13.12, ruff 0.17.6, mypy 2.4.1). Crates were upgraded to the latest versions on crates.io, notably axum 0.8.9, esp-idf-svc 0.54.2 (esp-idf-hal 0.48.0, esp-idf-sys 0.39.0) and embuild 0.33.7. No Node.js manifest exists.

| Check | Outcome |
|---|---|
| `make ci`: rustfmt, ruff + strict mypy, `./scripts/test.sh` (`cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`), relay build | **PASS**: 12/12 structural checks; 7,237 codec assertions; 21/21 Rust tests; no Clippy warnings; release relay build |
| `RUSTFLAGS=-W rust-2024-compatibility` on the pre-upgrade code | One finding: a tail-expression drop-order change in the relay `proxy` timeout path. On a timeout, the reply receiver could close before `PendingGuard` quarantined the tunnel. **Fixed** by borrowing the receiver; the lint is now clean |
| `make audit`: gitleaks, trivy (`Cargo.lock`, `uv.lock`), `cargo audit` | **PASS**: no leaks; 0 vulnerabilities across 247 crates; 1 informational warning (`chrono` unmaintained, ESP build tooling). The 9 earlier `heapless` warnings were resolved by heapless 0.9 |
| ESP-only code (`cfg(target_os = "espidf")`) | **Not compiled.** Every API used was checked against the esp-idf-svc 0.54.2 / esp-idf-hal 0.48.0 sources; three call sites were migrated (`Peripheral` wrapper removed, `Modem<'static>`, WebSocket `Text(WebSocketMessage)` now accepted only via `complete_str()`) |

ESP Xtensa builds (which need the `esp` 1.100 toolchain), FAP SDK builds and hardware gates were **not** run. ESP-IDF stays at v5.2.5, which esp-idf-sys 0.39 deprecates but still builds with a warning.

## Release workflow — 2026-12-04

`.github/workflows/release.yml` was added: tag/`workflow_dispatch` only, signing, draft release. Actions are pinned to the commit SHAs of their latest releases: checkout v7.0.1, upload-artifact v7.0.2, download-artifact v8.0.2, cosign-installer v4.1.4 with cosign v3.1.6. Runners are `ubuntu-26.04`, `ubuntu-26.04-arm` and `macos-26`.

| Check | Outcome |
|---|---|
| actionlint 1.7.12 (with shellcheck on `run:` blocks) | **PASS** (26.04 labels declared in `.github/actionlint.yaml`) |
| zizmor 1.33.1, `--persona auditor`, online audits | **PASS**: no findings, including impostor-commit and known-vulnerable-action checks |
| Structural check, plus 8 negative mutations (top-level write, unpinned action, PR trigger, branch push, no concurrency, extra write scope, persisted credentials, non-draft release) | **PASS**; every mutation rejected |
| `scripts/release/*.sh` run locally | **PASS**: version/tag check, Apple mode selection (none / partial fails / complete), locked `aarch64-apple-darwin` build, macOS zip, checksums and cosign selection, draft creation and refusal to modify a published release. `cosign` and `gh` were recording stand-ins |
| `make ci`, `make security`, all pre-commit hooks | **PASS** |

**Not run:** the workflow on GitHub, the Linux musl builds (`tar --sort` needs GNU tar, so Linux packaging only runs on the runners), real Apple codesigning or notarization (no certificate here), and real Sigstore signing. The first tagged run is the first end-to-end test.

## Identity, tray and release update — 2026-12-11

Changes: product name `Flipper MCP`, identifier `com.devsolux.flipper`, project icon `assets/flipper.png`, the relay lifecycle service and optional desktop tray (Restart, Quit), `--env-file`, `make clean`/`make clean-all`, and Ubuntu 24.04 LTS release runners (`ubuntu-24.04`, `ubuntu-24.04-arm`; `macos-26` unchanged). Release actions were re-checked against their latest releases (checkout v7.0.1, upload-artifact v7.0.2, download-artifact v8.0.2, cosign-installer v4.1.4, cosign v3.1.6): already current. The actionlint label override is gone because actionlint 1.7.12 knows every label used.

| Check | Outcome |
|---|---|
| `make ci` (macOS, Rust 1.100.1) | **PASS**: 13/13 structural checks; 7,237 codec assertions; 27/27 Rust tests by default and 12/12 relay tests with `tray` (29 distinct); Clippy `-D warnings` clean with and without `tray`; release relay build |
| `make security` | **PASS**: no leaks; trivy 0 HIGH/CRITICAL in `Cargo.lock` and `uv.lock`; actionlint and zizmor (`auditor`) report no findings |
| `cargo audit` | **PASS** after a lockfile-only fix: serde_json 1.0.154 → 1.0.157 (RUSTSEC-2026-0649, -0650, -0659; -0650 is a stack overflow on untrusted `Value` input, which the relay parses) and the yanked serde 1.0.229 → 1.0.230. Four informational "unmaintained" warnings remain: `chrono` (ESP build tooling) and `zbus_names`/`zvariant`/`zvariant_derive` (Linux tray backend only) |
| Headless relay, release build, dummy tokens | **PASS**: a group-readable settings file is refused; `/health` answers; `SIGHUP` restarts on the same port; a `SIGHUP` with invalid settings is refused and the relay keeps serving; `SIGTERM` exits 0 after a graceful stop |
| Tray relay (`--tray`), release build, macOS | **PASS**: starts as a menu-bar app and serves `/health`; `SIGHUP` restarts; `SIGINT` quits gracefully and exits 0. The menu items use the same command channel; they were **not** clicked in this session |

**Not run:** the Linux tray build (the Linux Rust target is not installed here) and Windows; a tray session on a Linux desktop; the workflow on GitHub, including the Ubuntu 24.04 musl builds; real Apple signing with `--identifier com.devsolux.flipper`.

## First release run — v1.0.0, 2026-12-11

Release run 48762642050 (tag `v1.0.0`) built all three relays on GitHub: `x86_64-unknown-linux-musl` (`ubuntu-24.04`), `aarch64-unknown-linux-musl` (`ubuntu-24.04-arm`) and `aarch64-apple-darwin` with the tray (`macos-26`; no `APPLE_*` secrets, so cosign mode). Signing failed twice for the same external reason: Sigstore's Rekor answered `500 unexpected result from transparency log` and cosign gave up after its two built-in attempts. The first attempt failed on the second archive, the re-run on `SHA256SUMS` after three successful signatures. No draft release was created.

Fix: `scripts/release/sign.sh` retries each signature up to four times with linear backoff and removes any partial bundle between attempts. This was tested locally with a failing `cosign` stand-in: two failures per file all recovered on the third attempt, a permanent failure exits non-zero after four attempts with no bundle left behind, and invalid tuning values are rejected. `v1.0.0` was moved to the commit with the fix before any release existed, and the workflow was run again.

Run 48763443593 (`v1.0.0` at `3edc680`) **succeeded** and created the draft release "Flipper MCP 1.0.0" with eight assets. Rekor was still failing intermittently: the x86_64 archive and `SHA256SUMS` each needed all four attempts. If that recurs, raise `SIGN_ATTEMPTS` within the job's 15-minute limit. The downloaded assets were verified locally:

| Check | Outcome |
|---|---|
| `shasum -a 256 -c SHA256SUMS` | **PASS** for all three archives |
| `cosign verify-blob`, identity `https://github.com/devsolux/flipper/.github/workflows/release.yml@refs/tags/v1.0.0`, GitHub OIDC issuer | **PASS** for `SHA256SUMS` and all three archives |
| Archive contents | Each holds `flipper-mcp-relay`, `LICENSE` and `README.md`. Linux binaries are statically linked (x86_64 static-pie, aarch64 static); macOS is an arm64 Mach-O |
| macOS release binary | `--version` prints 1.0.0. `--tray` with dummy tokens serves `/health` and quits gracefully on `SIGINT` (exit 0) |

**Not run:** the Linux binaries (no Linux host here) and Apple notarization (no `APPLE_*` secrets, so the macOS archive is cosign-signed and unsigned by Apple). The release is a **draft**; publishing is a manual maintainer step.

## Release notes and clean targets — 2026-12-11

| Check | Outcome |
|---|---|
| `scripts/release/notes.sh` against the v1.0.0 asset names | **PASS**: downloads table, the `## 1.0.0` changelog section, full-changelog link and verification commands. With a notarized archive and no bundle, it prints the `codesign` check instead |
| `notes.sh` with a version missing from `CHANGELOG.md` | **PASS**: exits 1 and names the missing section |
| `make clean` in a scratch repository with dummy artifacts | **PASS**: removes `target/`, `build/`, `dist/`, `*.elf`/`*.bin`/`*.fap`/`*.map`, `__pycache__`/`*.pyc`, lint and coverage caches and `.DS_Store`. Keeps source, lock files, `config/relay.env`, `config/config.txt`, `.env`, logs and everything inside installed trees |
| `make clean-all` in the same scratch repository | **PASS**: also removes `.venv`, `.embuild`, ESP managed components, `.ufbt` and `sdkconfig`, and uninstalls the pre-commit hooks (with `pre-commit` and through the fallback without it). It leaves an unrelated custom hook alone, and a second run succeeds |
| shellcheck, `make ci`, `make security` | **PASS** |

**Not run:** `make clean-all` with the launchd audit agent installed (it calls the existing `make audit-unschedule`), and `make clean`/`make clean-all` in this working checkout.

## Agent instructions and skills — 2026-12-13

| Check | Outcome |
|---|---|
| Agent Skills frontmatter rules for `dependency-and-runtime-standards`: YAML parse (Ruby Psych), no duplicate keys, only spec fields, name rules and directory match, description 1–1024 characters, relative references | **PASS** for the canonical directory and through the Claude Code link (description 456 characters, 118 lines). A deliberately invalid skill fails the same check |
| `.claude/skills/dependency-and-runtime-standards` | **PASS**: Git mode `120000`, relative target `../../.agents/skills/dependency-and-runtime-standards`, resolves inside the repository; no broken links |
| Fresh detached checkout of the staged tree | **PASS**: the link resolves and the skill validates |
| Static discovery: Claude Code (`.claude/skills/`) and Codex (`.agents/skills/`) | **PASS**: each finds one skill, and both resolve to the same directory. No nested skill or instruction files |
| `CLAUDE.md` | **PASS**: one `@AGENTS.md` import; `AGENTS.md` is 6,259 bytes (Codex default limit 32 KiB) |
| `.gitignore` | **PASS**: ignores `CLAUDE.local.md` and `**/.claude/settings.local.json`; `CLAUDE.md` and `.claude/skills/` stay tracked |
| `python3.12 scripts/check_project.py` and `git diff --check` | **PASS: 13/13**, including internal Markdown links |

**Not run:** the official `skills-ref` validator (not installed; the checks above reimplement its documented rules), runtime skill listing (Claude Code 2.1.282 has no read-only listing command, and Codex is not installed here), Windows checkouts (symlinks need `core.symlinks`; no Windows workflow is documented), and `make ci`/`./scripts/test.sh` (the change touches no code).

## MIT licensing — 2026-12-22

The DevSolux notice in `LICENSE` is now yearless, and the upstream notice `Copyright (c) 2026 Rooster Coop LLC` is restored. This baseline derives from [flipper-mcp](https://github.com/roostercoopllc/flipper-mcp): all 113 modified or removed paths in `docs/CHANGED_FILES.md` exist in that repository, and the two license files differed only in the copyright line.

| Check | Outcome |
|---|---|
| MIT body in `LICENSE` and the copies in `firmware/`, `relay/` and `flipper-app/` against the SPDX and OSI texts (whitespace and quote style normalized) | **PASS**: identical; the four files are byte-identical |
| Structural check, plus 4 negative mutations (upstream notice removed, year added, drifted copy, changed Cargo license) | **PASS: 14/14**; every mutation rejected |
| `make ci` (macOS, Rust 1.100.1) | **PASS**: 7,237 codec assertions; 27/27 Rust tests by default and 12/12 relay tests with `tray`; Clippy clean; release relay build |
| gitleaks, `trivy fs` HIGH/CRITICAL, actionlint, zizmor (`auditor`) | **PASS**: no findings |
| `cargo metadata`, `cargo package --list`, `uv lock --check` | **PASS**: both crates report `MIT` and list `LICENSE`; the packed `flipper-mcp` crate contains it; lock files unchanged |
| `scripts/release/package.sh` for `aarch64-apple-darwin` | **PASS**: the zip holds the binary, `README.md` and the complete `LICENSE` |

**Not run:** the Linux archives (GNU tar is not installed here; they use the same staging step), firmware and FAP builds. The published v1.0.0 source and archives are unchanged and lack the upstream notice. `assets/flipper.png` shares its XMP original document ID with the icon of qFlipper (GPL-3.0); it is outside the MIT license, and permission to distribute it is unconfirmed. Release archives do not include the license notices of the linked Rust dependencies.

## Version 1.0.1 — 2026-12-22

At this point, before the dependency upgrade and bug fixes recorded at the end of this file, runtime code differed from the `v1.0.0` tag only in the version string, including the `PING|`/`PONG|` handshake on both sides. Firmware and companion must therefore be updated together.

| Check | Outcome |
|---|---|
| Parts of `make ci`, run separately (macOS, Rust 1.100.1): rustfmt, ruff + mypy, `./scripts/test.sh`, `./scripts/build-relay.sh` | **PASS**: 14/14 structural checks; 7,237 codec assertions; 27/27 Rust tests by default and 12/12 relay tests with `tray`; Clippy clean; release relay build |
| gitleaks, `trivy fs` HIGH/CRITICAL, actionlint, zizmor (`auditor`) | **PASS**: no findings |
| `Cargo.lock`, `uv.lock` | **PASS**: only this project's own version changed |
| Release scripts for 1.0.1, `aarch64-apple-darwin` | **PASS**: the binary prints `1.0.1`; `version.sh` accepts tag `v1.0.1`; the zip holds the complete `LICENSE`; `notes.sh` uses the `## 1.0.1` changelog section |

**Not run:** firmware and FAP builds, so the new handshake is checked only as matching source strings; the Linux archives; the release workflow on GitHub.

## Tests present but not executed

The 2026-12-04 run above executed the host Rust tests. The rest of this section records the original preparation environment.

There are **21 Rust tests**: 17 in `firmware/tests/core.rs` and four in `relay/src/lib.rs`. They cover deterministic permissions, malformed RPCs, notification non-execution, common stop authority, settings rollback, injection/path limits, wire decoding, bounded logs, busy adapters, correlated Marauder diagnostics, relay authentication, request ID preservation, cancellation and connection-generation cleanup. These tests were written, not run.

No Cargo, Rust toolchain, ESP Xtensa toolchain, Flipper SDK or ufbt was available in the preparation environment. Therefore Rust compilation, dependency resolution, Clippy, rustfmt, native ESP builds and FAP SDK builds remain **unverified**. The C compiler tested the shared platform-independent production codec only, not the complete FAP application or its native SDK bindings.

## Release blockers

- Test ESP-IDF v5.5.7 on a board, including a relay that answers with a redirect. The builds themselves pass, see the sections of 2027-01-01.
- Exercise the hardware matrix and failure cases in `docs/BUILD.md`, including actual API/export compatibility, power/memory/stack/flash-partition use, GPIO invariance, file semantics, BLE/native radio lifecycle, TLS validation, WebSocket fragmentation/reconnection/destructor failure, local stop and cable/board/companion loss.
- Implement and verify any additional Marauder commands needed by the project. **61 of the 62 inventoried commands have no MCP executor in this version.**

No source entry is marked hardware-verified. Version **1.0.0** identifies the current source; it is not evidence that the release blockers have passed.

## Dependency upgrade — 2026-12-23

`cargo update` moved about 34 crates, including tokio 1.54.1 → 1.55.0, hyper 1.13.0 → 1.13.1, tracing 0.1.44 → 0.1.45 and embuild 0.33.7 → 0.33.8. Dev tools: mypy 2.4.1 → 2.5.0, ruff 0.17.6 → 0.17.8, cosign v3.1.6 → v3.1.7. ESP components: `esp_websocket_client` 1.1.0 → 1.9.0, `mdns` 1.3.0 → 1.16.1. Rust 1.100.1, the pinned actions, `esp-idf-svc` 0.54.2 and the other direct crates were already current. `generic-array` 0.14.7 and `matchit` 0.8.4 are held back by their dependents.

| Check | Outcome |
|---|---|
| Release notes of the main upgraded packages (tokio, hyper, hyper-util, tracing, tracing-subscriber, muda, ruff, cosign, `mdns`) and the `esp_websocket_client` source | Read; only the WebSocket component needs a code change. The release notes of the remaining transitive crates and mypy were **not** read |
| `mdns` 1.16.1 against the bindings | **PASS** (source comparison): every function `esp-idf-svc` 0.54.2 calls has the same signature as in 1.3.0 |
| `tunnel/client.rs` against a host stand-in for the WebSocket bindings (scratch crate, not in the repository) | **PASS**: the start-up event is ignored, and a connection error or an error while connected ends the session. The previous code fails the same test |
| `cargo audit`, trivy, actionlint, zizmor | **PASS**: no vulnerabilities; four allowed "unmaintained" warnings |

**Not run:** the ESP Xtensa build. The component versions are declared but have not been resolved or compiled. ESP-IDF stays at v5.2.5 for the reason given in `docs/BUILD.md`; Espressif's support for the v5.2 series has ended.

## Bug hunt — 2026-12-23

A source review of the relay, board, companion and scripts, compared with the Flipper firmware 1.5.1, `esp-idf-svc` 0.54.2 and MCP 2025-11-25 sources. The fixes are listed in `CHANGELOG.md` as of commit `1d78333`.

| Check | Outcome |
|---|---|
| `flipper_mcp.c` type-checked on the host against prototypes generated from the firmware 1.5.1 export list, with hand-written type stubs (scratch harness, not in the repository) | **PASS**: no errors or warnings; every SDK function it calls is exported, apart from those in the linked `ble_profile` library |
| Sub-GHz, BLE keyboard, IR, RFID, iButton, power and log handlers run against mocks of the firmware rules (address and undefined-behavior sanitizers) | **PASS** for all 22 scenarios. The previous source fails 16 of the 21 that apply to it, including decoding inside the capture interrupt |
| New Rust tests run against copies with the relay idle limit, backoff threshold or Marauder argument check removed | **PASS**: each copy fails its test |
| New structural check run against the previous companion source | **PASS**: rejected |
| `make ci` (macOS, Rust 1.100.1, Python 3.12) | **PASS**: 15/15 structural checks; 7,264 codec assertions; 31/31 Rust tests by default and 14/14 relay tests with `tray`; Clippy, rustfmt, ruff and mypy clean; release relay build |
| `make security` | **PASS**: no findings |

**Not run:** the ESP Xtensa and FAP SDK builds, and any physical device. The WiFi reconnection in `main.rs` was checked only against the driver source. The floating-point `sscanf` failure in `ir_tx_raw` was inferred from the firmware's build flags, not reproduced. The host mocks model the firmware; they do not replace a radio or Bluetooth test.

## MCP 2026-07-28 — 2026-12-23

The board and the relay moved from MCP 2025-11-25 to 2026-07-28, following the published specification and its `schema.json`. Earlier sections of this file describe the state before this change.

| Check | Outcome |
|---|---|
| `mcp/transport/streamable.rs` compiled unchanged on the host against the real `embedded-svc` 0.29 traits and a stand-in for the ESP HTTP server (scratch harness, not in the repository) | **PASS**: no errors or warnings |
| 23 checks each against that board server and against the release relay with a WebSocket device around a mock Flipper: the results and most errors validated against the official schema, headers, versions, removed methods, credentials and `Origin` | **PASS**; only the valid tool calls reached the mock device |
| `scripts/test-connection.py` against both | **PASS** |
| Claude Code 2.1.282 `mcp list` against both | **PASS**: connected. This covers discovery and the tool list, not a tool call |
| Copies of the source with one of the six new checks removed (tool name, method and version header, body metadata, relay header check, repeated headers) | **PASS**: each copy fails a test |
| `make ci` (macOS, Rust 1.100.1, Python 3.12) | **PASS**: 16/16 structural checks; 7,264 codec assertions; 36/36 Rust tests by default and 15/15 relay tests with `tray`; Clippy, rustfmt, ruff and mypy clean; release relay build |
| `make security` | **PASS**: no findings |

**Not run:** the ESP Xtensa build and any physical device. The stand-in does not model the ESP server's memory or socket limits.

## Mac app and release signing — 2026-12-24

`Flipper MCP.app` was added for SoluxHub, and the release workflow moved to the five Apple secrets that every DevSolux repository uses, with Sigstore for every file in every run. All tests ran on macOS 27.3.1 (Apple silicon) with a temporary `HOME` and dummy tokens. Nothing was installed, published or released.

| Check | Outcome |
|---|---|
| `make app`, then SoluxHub's own package check with bundle ID, version and repository | **PASS**: accepted once cosign signs it. The only thing it misses is the Sigstore bundle, which exists only in the workflow |
| First start without a settings file, from the packed app | **PASS**: `relay.env` created from the example with mode `600`, its folder with `700`; the menu names both missing tokens; the app writes nothing into its bundle |
| **Quit** in the menu, a quit request from macOS and `SIGTERM`, each while a mock board still worked on a request | **PASS**: the client got its answer after 3 to 5 seconds, then the process ended with exit 0. No process and no open port remained, and no token was in the log |
| The menu items were triggered through AppKit by a test library loaded into the app (scratch harness, not in the repository), not with the mouse. The call to the text editor was recorded, not run | **PASS** |
| Opened with `open`; hardened runtime (signed without a name); settings file readable by others | **PASS**: starts and quits; the relay refuses the file and the menu says why |
| Arguments, a link to the program in the bundle, and the plain binary | **PASS**: command line behavior as before |
| Every `run:` block of `release.yml` from the version check to the draft, with stand-ins for `cosign`, `gh`, `security`, `xcrun` and the secrets | **PASS** for the three signing cases, an Apple ID without a certificate, and refreshing a draft. Half a login, half a certificate, an unreadable certificate, no valid identity, the wrong team, a refusal by Apple, a permanent Sigstore failure and a published release each stop the run |
| `scripts/release/apple.sh sign` with the real `security` and `codesign` and a self-made certificate, in a temporary keychain | **PASS**: refused as untrusted; with that question skipped, signed with hardened runtime and timestamp and then refused because of the team. The keychain was removed again |
| The previous relay with `--tray`, asked by macOS to quit while a request ran | It ended at once and the client lost its answer, which confirms the fix |
| `make ci` (macOS, Rust 1.100.1, Python 3.12) | **PASS**: 17/17 structural checks; 7,264 codec assertions; 36/36 Rust tests by default and 17/17 relay tests with `tray`; Clippy, rustfmt, ruff and mypy clean; release relay build |
| `make security` | **PASS**: no findings |

**Not run:** the workflow on GitHub; a real Developer ID signature, notarization and ticket; real cosign signing; installation and an update through SoluxHub; macOS 11, which `Info.plist` names because the program is built for it; the Linux tray build. The app icon comes from a 256-pixel image, while Apple's largest size is 1024 pixels.

## Release contract — 2026-12-24

The release workflow was rebuilt to publish a complete release in one step, with Macs with Intel and disk images as new targets, and the full checks moved from the pre-push hook to `make release-check`. Everything ran on macOS 27.3 (Apple silicon), while other builds used all processor cores. No tag, release, workflow run, commit or push was made in this repository, and no real secret was used.

| Check | Outcome |
|---|---|
| `make ci` | **PASS**: 17/17 structural checks; 7,264 codec assertions; 36/36 Rust tests by default and 17/17 relay tests with `tray`; rustfmt, ruff, mypy, shellcheck and Clippy clean; release relay build. 10 minutes on the busy Mac |
| `make security` | **PASS**: no leaks, 0 HIGH/CRITICAL, no findings from actionlint and zizmor (`auditor`, online). One finding is accepted in `.github/zizmor.yml` |
| `make audit` | **PASS**: no known vulnerability. Four "unmaintained" notes (`chrono`, `zbus_names`, `zvariant`, `zvariant_derive`). Outdated: Rust 1.100.1 (1.101.0 exists), thiserror, uuid, tray-icon, generic-array, matchit |
| Temporary copy with version 1.0.2: `make release-check`, then `make release-tag` | **PASS** in 175 seconds; the tag was created. It refused without a passed check, with an uncommitted file and on a later commit |
| Git hook in that copy | **PASS**: 3.4 to 4.0 seconds, also for a commit with every changed file. Its first run found a long line in `tests/stand-ins/gh`, which `make py-lint` did not cover; it does now |
| `make test-release`: 24 tests of the release scripts and the steps of the workflow, with stand-ins for Apple's tools, cosign, `gh` and the secrets | **PASS**: every signing case, incomplete and refused secrets, a weaker signature than before, wrong, missing and additional files, Sigstore and upload failures, a higher release in the meantime, and a manual run that selects a tag and publishes nothing |
| Structural check, plus 15 negative mutations (other triggers, a second workflow, an unpinned action, wrong permissions, checkout in `sign`, no timeout, other runner, other secret, pre-push hook and more) | **PASS**; every mutation rejected |
| `make app` for both architectures | **PASS**: archive and disk image unpacked again; content, architecture, version and signature correct. The arm64 programs start and report 1.0.1. The Intel ones were **not started**: this Mac has no Rosetta |
| The app started from the unpacked archive with a temporary `HOME` | **PASS**: creates its settings file with mode `600`, ends with exit 0 on `SIGTERM`, changes nothing in its bundle |
| Static Linux aarch64 program, packed and started in an `ubuntu:24.04` container without network | **PASS**: reports 1.0.1 |

**Not run:** the workflow on GitHub; Developer ID signature, notarization and ticket with real credentials; Sigstore's keyless signature and GitHub's attestation; the Intel programs; the Linux x86_64 program; SoluxHub's own check of the packages.

## Languages of the menu — 2026-12-25

The tray menu got six languages. Everything ran on macOS 27.3 (Apple silicon). The real app was a copy with its own bundle ID, a temporary `HOME` and dummy tokens; the preferred languages were set for that ID only, never for the user. A test library loaded into the app (not in the repository) read the menu, triggered its items through AppKit and took pictures.

| Check | Outcome |
|---|---|
| `./scripts/test.sh` | **PASS**: 17/17 structural checks; 7,264 codec assertions; Rust tests by default and with `tray`; Clippy clean |
| New unit tests: choice of the language, saved setting, failed save, six complete catalogs with equal placeholders, form of address, direction of Arabic, fallback for one missing message | **PASS** |
| Real app with `it-IT, de-AT, fr-FR`, then `tr-TR` while it ran | **PASS**: German, then Turkish as soon as the menu opened |
| French chosen, restart with a German system, then Automatic, then a restart with an Arabic system | **PASS**: French stayed; German at once; Arabic after the restart; the settings file was the same as before the first choice |
| Arabic: menu, submenu, status and error with an address and a setting name | **PASS**: mirrored; address and name keep their order |
| Write-protected settings file | **PASS**: the language applies, the menu says that it is not saved, the file is unchanged. Writable again, **Restart** saved it |
| Three switches with an open connection to the relay | **PASS**: the relay did not restart and answered on that connection |

**Not run:** the Linux tray, also not compiled; real key presses and VoiceOver in the menu, which are AppKit's own; a review of the translations by native speakers.

## Dependency update — 2026-12-25

`cargo update` moved 11 crates: thiserror 2.0.21 → 2.0.24, uuid 1.29.3 → 1.30.0, the wasm-bindgen family by one patch, and tray-icon 0.28.0 → 0.29.0, whose only API change is a new field of a click event that the tray does not use. The release builds with Rust 1.101.0 instead of 1.100.1; the checksum of its manifest matches the published one. The Python tools, every GitHub Action, cosign and both ESP managed components were already on their latest release.

| Check (macOS 27.3, Apple silicon) | Outcome |
|---|---|
| `./scripts/test.sh` with Rust 1.101.0 | **PASS**: 17/17 structural checks; Rust tests by default and with `tray`; Clippy clean |
| `cargo check` of the workspace with `tray` and Rust 1.100.0, the version of the `esp` toolchain | **PASS** |
| `./scripts/build-relay.sh`; `make app` for both architectures; start and `SIGTERM` of the arm64 app with a temporary `HOME` | **PASS**. The Intel programs were not started: this Mac has no Rosetta |
| `make fmt-check`, `make py-lint`, `make workflow-lint`, `make test-release` | **PASS** |
| `cargo audit` | **PASS**: no known vulnerability. Four "unmaintained" notes as before (`chrono`, `zbus_names`, `zvariant`, `zvariant_derive`) |

**Held back:** matchit 0.8.4 and generic-array 0.14.7, which axum and crypto-common require in exactly these versions, and ESP-IDF v5.2.5 for the reason given in `docs/BUILD.md`. **Not run:** the ESP Xtensa build and the Linux builds.

## Menu after Apple's guidelines — 2026-12-25

The menu, its icon and the app icon follow Apple's Human Interface Guidelines as of December 2026. Everything ran on macOS 27.3 (Apple silicon), the real app as a copy with its own bundle ID, a temporary `HOME`, dummy tokens and its own port. A test library loaded into the app (not in the repository) read the menu, triggered its items through AppKit and took pictures. The source version went from 1.0.1, which was never released, back to 1.0.0 at the maintainer's request. The published `v1.0.0` is unchanged and has an older source.

| Check | Outcome |
|---|---|
| `./scripts/test.sh` | **PASS**: 17/17 structural checks; 7,264 codec assertions; Rust tests by default and with `tray`; Clippy clean |
| New unit test: dot, title, details, and **Start** or **Restart** for a running relay, a refused restart and a failed start | **PASS** |
| `make fmt-check`, `make py-lint`, `make shell-lint`, `make test-release` | **PASS**; the release test first found old mentions of 1.0.0 that looked like forgotten copies, now reworded |
| `./scripts/build-relay.sh`, `make app` for Apple silicon | **PASS** |
| First start, running, refused restart, failed start, **Start**, **Quit** in the packed app | **PASS**: dot, texts and item names fit each state; the relay answered during a refused restart; Quit ended the app |
| Pictures: dark in English, German and Arabic, light in English; notice for a language that is not saved | **PASS**: texts wrap and align with the items, Arabic is mirrored |
| App icon as macOS draws it at 512, 128, 64, 32 and 16 points | **PASS** at every size, after images below 64 pixels were left out: macOS framed those in gray |
| Icon in the menu bar | **PASS**: one-color template image of 18 points, dimmed while no relay runs, with the state as its accessibility label |

**Not run:** real key presses for ⌘R, ⌘, and ⌘Q; VoiceOver itself; macOS versions before 27, where the state may start up to two points beside the other items; the Linux tray, also not compiled; the Intel app; firmware and FAP builds with the changed version; a review of the translations by native speakers.

## New start and texts about updates — 2026-12-26

The changelog begins again with one section, and all texts say the same about installation and updates: SoluxHub does both with data from DevSolux Studio, and the app has no update logic. No program code changed. Sections above that name `v1.0.0` of 2026-12-11, 1.0.1 or 1.0.2 describe copies from before the new start.

| Check (macOS 27.3, Apple silicon) | Outcome |
|---|---|
| `./scripts/test.sh --static`, `make py-lint`, `make shell-lint`, `make test-release` | **PASS**: 17/17 structural checks; 7,264 codec assertions; 24 release tests |
| `notes.sh` for this version | **PASS**: the text of the new changelog section, the download by hand first |
| `newest.sh` and `check-previous.sh` against a real repository without releases (read only) | **PASS**: they find nothing to compare and end without an error |
| Search for an updater, its keys and update files | **PASS**: only the rule in `AGENTS.md` and the test that forbids them |
| Settings of the earlier release against this source | **PASS**: the example files `relay.env` and `config.txt` have the same keys, and `firmware/src/config` is unchanged |

**Not run:** Rust tests and builds, because no program code changed; the workflow on GitHub, which has not run in its present form.

## About window and changelog format — 2026-12-27

The Mac menu got **About Flipper MCP**, and `CHANGELOG.md` uses the headings of Keep a Changelog (`## [X.Y.Z] - YYYY-MM-DD`). Everything ran on macOS 27.3 (Apple silicon) with Rust 1.101.0. The packed app ran outside the source tree with a temporary `HOME`, in a sandbox without any network and without access to this repository. A test library loaded into the app (not in the repository) chose the menu item, sent key and scroll events and took pictures.

| Check | Outcome |
|---|---|
| `./scripts/test.sh` | **PASS**: 17/17 structural checks; 7,264 codec assertions; Rust tests by default and with `tray`; Clippy clean |
| Choice of the section: other versions, prerelease, twice, missing, empty, wrong or no date, CRLF, nested lists, headings in code and quotations, private links | **PASS** (unit tests in `relay/src/changelog.rs`) |
| Notes of another version, damaged or empty notes at run time | **PASS**: treated as missing |
| `relay/tests/about_window.rs` with the real window: one entry, no notes and 1,000 entries | **PASS**: the panel is 450 points high and the window has the same size each time; End reaches the last line; long lines wrap; a low screen shortens only the panel, and it returns to 450 points |
| Build from a copy without `.git`, offline, with private links and other versions in the changelog | **PASS**: the bundle holds only the section of the version; a changed version or changelog changes it; without a section or file it is empty |
| Packed app: open, choose again, Escape, ⌘W, open again, six languages, light and dark | **PASS**: one window; the reading position stays, and a new window starts at the top; closing returns to the app that was in front; no network socket |
| Packed app built without a changelog | **PASS**: name and version stay, the panel says that there are no notes |
| `make app` for Apple silicon; `cargo check` with `tray` and Rust 1.100.0; `make py-lint`, `make shell-lint`, `make test-release` | **PASS** |
| `cargo audit` | **PASS**: no known vulnerability, the same four "unmaintained" notes. New crates: pulldown-cmark 0.13.6 and unicase 2.10.0, used only while building and testing |

**Not run:** a click with a real mouse and VoiceOver; a second display and a changed resolution, for which the test only passes another area to the window; larger system text; the Intel app; macOS versions before 27; the Linux tray, which has no About item and was not compiled; a review of the translations by native speakers.

## Update, first device builds and bug hunt — 2027-01-01

`cargo update` moved 33 crates, including esp-idf-svc 0.54.2 → 0.54.3, esp-idf-hal 0.48.0 → 0.48.1, tokio 1.55.0 → 1.55.1 and flate2 1.1.11 → 1.2.0. ESP-IDF went from v5.2.5 to v5.3.6, because esp-idf-hal 0.48 does not compile with the later releases of the 5.2 series. `generic-array` 0.14.7 and `matchit` 0.8.4 are held back by their dependents. Then the project was cleaned with `make clean-all` and set up again with `make setup`. The firmware and the companion were built for the first time, in a folder outside the repository, and this showed most of the faults below.

| Fault, now fixed | Evidence |
|---|---|
| The companion did not compile with a real SDK | Compiler errors with SDK 1.5.1 |
| Long configuration lines lost bytes on the way to the board: its UART driver and hardware hold about 500 bytes and the main loop reads every 250 ms | Sources of the driver; not provoked on a board. The companion's encoder makes 658 bytes of a configuration with a relay and all 34 tools |
| `DEVICE_BUSY` although nothing was running | New test, fails with the old code |
| Deeply nested JSON could overflow the stacks of the board: 512 bytes for each object, and the parser allows 128 levels | Frame sizes in the real firmware; calculated, not provoked on a board |
| Every token of a JSON answer became an HTTP chunk of its own: 727 for the list of nine tools, now 3 | New test, fails with the old code |
| `nfc_emulate` crashed the Flipper with tags it cannot emulate | Sources of firmware 1.5.1, compared with its table of listeners |
| `subghz_rx` crashed the Flipper when a CAME Atomo or Alutech AT-4N remote was received | The firmware's own two functions, run on the host |
| `ble_beacon` sent a given address backwards | Sources of the firmware's beacon app; native test of the parser |
| The board answered invalid UTF-8 without a JSON error | Comparison with `docs/PROTOCOL.md` and the relay |

| Check (macOS 27.3, Apple silicon, Rust 1.101.0) | Outcome |
|---|---|
| `./scripts/test.sh` | **PASS**: 17/17 structural checks; 7,270 codec assertions; 25 firmware tests; 27 relay tests, 36 and 13 with `tray`; Clippy clean |
| `./scripts/build.sh` and `./scripts/build.sh --marauder` with `esp` 1.100, ESP-IDF v5.3.6 | **PASS** without a warning; images of 1.46 MB. Clippy for the device code is clean too |
| `components_esp32s2.lock` of this build | Reviewed: `mdns` 1.16.1 and `esp_websocket_client` 1.9.0 with the hashes of Espressif's registry |
| Companion with `ufbt` 0.2.6 and SDK 1.5.1 (f7, API 88.2) | **PASS** |
| Stacks, added up from the frames in the firmware | 12 levels of JSON need about 9 KB of the 12 KB of the HTTP task |
| The built relay against 15 valid and hostile requests over HTTP | **PASS**: every answer as documented, no token in the log, clean stop |
| `make fmt-check`, `make py-lint`, `make shell-lint`, `./scripts/build-relay.sh` | **PASS** |
| `cargo audit` | **PASS**: no known vulnerability, the same four "unmaintained" notes |

**Not run:** anything on a board, a Flipper or with radio, so the tests on hardware in `docs/BUILD.md` are all open; the Linux and Intel builds; the release workflow.

## Move to ESP-IDF 5.5 — 2027-01-01

ESP-IDF went from v5.3.6 to v5.5.7, because the support for 5.3 ends in January 2027; 5.5 is supported until January 2028. In this series the board could have been reached over IPv6, and the WebSocket component follows redirects with the bearer token. Both are blocked, see `docs/BUILD.md`. A third fault is older: ESP-IDF's WebSocket transport logged the whole upgrade request, with the token, when it could not send it. Its messages are now off.

| Check (macOS 27.3, Apple silicon, Rust 1.101.0) | Outcome |
|---|---|
| `./scripts/build.sh` and `./scripts/build.sh --marauder` with `esp` 1.100, ESP-IDF v5.5.7 | **PASS** without a warning; images of 1,446,752 and 1,450,032 bytes. Clippy for the device code is clean too |
| IPv6 in both firmware files | **PASS**: none of seven central IPv6 functions of lwIP is there, and the HTTP server opens an IPv4 socket. The firmware's library refuses to compile when IPv6 is on |
| Redirects in both firmware files | **PASS**: the only call that connects the WebSocket goes to the firmware's function. Its machine code turns 300 to 399 into an error, and by the component's source the connection then ends without a second request |
| `components_esp32s2.lock` of this build | Reviewed: only the version of ESP-IDF changed; both components have the hashes of Espressif's registry |
| Stacks, from the frames in the firmware | One level of JSON takes 480 bytes, 32 less than before; the limit of 12 levels stays |
| `./scripts/test.sh` | **PASS**: 18/18 structural checks; 7,270 codec assertions; 26 firmware tests; 27 relay tests, 36 and 13 with `tray`; Clippy clean |
| `make fmt-check`, `make py-lint` | **PASS** |

The first build stopped in a folder under `/private/tmp`, because ESP-IDF compares two spellings of that path; in the repository it passes.

**Not run:** anything on a board, as the owner decided: start, WiFi, mDNS, a relay that answers with a redirect, and the log when the upgrade request cannot be sent.

## Release of version 1.0.0 — 2027-01-01

`make release-check` passed for commit `3d01d6f`, and the tag `v1.0.0` points to it. [Run 53162085370](https://github.com/devsolux/flipper/actions/runs/53162085370) built, signed and published the release with 18 files. The published files were downloaded and checked on a Mac with Apple silicon:

| Check | Outcome |
|---|---|
| `make release-check`: format, lint, all host tests, relay build, secrets, vulnerabilities, workflow, 24 release tests | **PASS**: no known vulnerability, four "unmaintained" notes as before; every pinned action and tool is the latest release |
| `shasum -a 256 -c SHA256SUMS` | **PASS** for all eight files |
| `cosign verify-blob` with the identity of the workflow and this tag | **PASS** for the eight files and `SHA256SUMS` |
| GitHub attestation | **PASS** for the eight files; by design it does not cover `SHA256SUMS` itself |
| Mac app and command line program for Apple silicon | **PASS**: version 1.0.0, app ID and signature intact, dated release notes inside, `--version` answers |
| Linux programs | **PASS**: static, for the right processor |

The Mac programs are signed without a name, because no Apple certificate is set: macOS blocks a copy downloaded with a browser until the user allows it.

**Not run:** the published Intel and Linux programs on this Mac (the workflow started each of them once); the published app's window and menu; anything on a board or a Flipper.
