# Working on Flipper MCP

Read this file, `README.md`, `docs/ARCHITECTURE.md`, `docs/PROTOCOL.md`, `docs/TOOL_COVERAGE.md`, and `VALIDATION.md` before making changes. Read the implementation and relevant tests; documentation is not proof that hardware behavior has been verified.

## Non-negotiable boundaries

- Preserve the native ESP32-S2 Rust server + Flipper companion FAP architecture. The optional relay forwards authenticated envelopes; it is not another policy engine or agent.
- The device-side fixed registry and deterministic policy authorize tool names and arguments. Never add a raw command passthrough, dynamic executable registration, LLM-based permission decision, or hidden alias.
- The companion executes native Flipper APIs using a custom, correlated UART protocol. It is not the stock Flipper CLI. UART0 is GPIO43/44 at 115200. Expansion/UART ownership and the initial PING handshake matter.
- One outstanding transaction per physical adapter. A timeout means uncertain outcome, not permission to retry. A cancelled/failed relay transaction quarantines its tunnel session.
- The server's enabled flag gates both local and relayed requests. A local stop does not preempt an already admitted physical operation.
- The relay's optional desktop tray (cargo feature `tray`) only starts, restarts and stops the relay, lets the user choose the menu's language and, on a Mac, shows the About window. Restart validates new settings before stopping the running relay; stop refuses new work and lets the admitted request finish. It is not a policy surface. `Flipper MCP.app` is the same program: started without arguments from inside its bundle, it shows the tray and reads `~/Library/Application Support/com.devsolux.flipper/relay.env` (`relay/src/app.rs`). Command line use never changes because of the app, and quitting ends everything the app started.
- Keep credentials out of Debug output, logs, errors, version control, URL parameters, test fixtures, and returned tool results. Test-only tokens must be clearly dummy values.
- Local provisioning, bearer authentication, origin rejection, exact opt-in tool names, bounds and the file sandbox are mandatory. Existing security tests must not be weakened to pass.
- Each capability entry must accurately say whether it is implemented in source, default-enabled, removed, or unimplemented. Do not count Marauder CLI names as working MCP tools.
- All radio, emulation, HID, configuration and storage-mutation tools are disabled by default. Nine read-only tools are allowed by default. Per-device/target authorization is still an operator responsibility; the allowlist is not a spectrum or target-permission database.
- Marauder is a separate MCU/firmware. `protocolinfo` only reports its maintenance-protocol features, not its complete WiFi/BLE/GPS feature matrix. No generic command fallback.

## Branch and commits

- `main` is the only branch. Work and commit directly on it. Never create another branch, locally or on GitHub, and no pull request. If a tool made a branch anyway, for example for a worktree, bring its commits to `main` and delete it.
- Commit and push only when the owner asks for it. Then make logical commits: each one holds one complete change with its tests and docs, and its message says what changed and why. Unrelated changes get separate commits.

## Checks and releases

- Do not run `make ci`, `make security`, `make audit` or `make release-check` for a commit, a push or at the end of a task. Run them only when the owner asks for a release or asks for one of them by name. The only exception: after you changed one of these commands, run it once.
- While working, run only the formatter, linter and tests of the part you changed. Report exactly which ones ran.
- The pre-commit hook checks format and secrets in seconds. Never skip it with `--no-verify`. There is no pre-push hook.
- Release, only when the owner asks for it: set version and changelog, commit, `make release-check`, `make release-tag`, push `main`, push only this tag. Stop if a check fails.
- GitHub Actions is only for releases and deployments. Never add a trigger for branches, pull requests or a schedule.

### Commands for the part you changed

From the repository root:

```bash
./scripts/test.sh --static             # Python structural checks + native C sanitizers
./scripts/test.sh                      # also Rust host tests and Clippy
./scripts/build-relay.sh               # build only
./scripts/build.sh                     # configured ESP toolchain, build only
./scripts/build.sh --marauder          # optional separate-MCU adapter
make fmt                               # rustfmt
make py-lint                           # ruff and mypy for scripts/ and tests/
make shell-lint                        # shellcheck
make workflow-lint                     # actionlint and zizmor, after a workflow change
make test-release                      # after a change to the release workflow or scripts/release/
make app                               # build, pack and check the Mac app
```

FAP SDK builds and physical-device test gates are described in `docs/BUILD.md`. Do not claim a test/build was run merely because a command exists.

### Release workflow

`.github/workflows/release.yml` is the only workflow. A pushed tag `v1.2.3` builds, signs and publishes a complete release in one step, or publishes nothing. A manual start is a dry run that never touches a release; start one only when the owner asks for it. Sigstore signs every file in every run, and `scripts/release/choose-signing.sh` decides how far Apple signs the Mac programs. `docs/BUILD.md` describes the whole process.

- `sign` and `publish` hold the write permissions, so they check out nothing and run no code from the repository. Their steps stay in the workflow file.
- `scripts/release/check_files.py` holds the list of files a release contains, and `scripts/release/version.py` the list of files that repeat the version.
- `scripts/check_project.py` and `tests/test_release.py` enforce these rules.

## Installation and updates

- Only SoluxHub installs and updates this app. It gets versions and downloads from DevSolux Studio, and the files are in this repository's GitHub releases.
- The app has no update logic of its own. Add none: no updater, no check for new versions, no update key, no `latest.json`.
- SoluxHub accepts a file only with its exact name, its Sigstore bundle from this repository's release workflow, the app ID and the version of the tag. Never change these without a new contract.

## Dependency and runtime standards

Before adding, upgrading or removing a dependency, touching manifests or toolchain files, or changing the release workflow's action pins or runner labels, follow [`.agents/skills/dependency-and-runtime-standards/SKILL.md`](.agents/skills/dependency-and-runtime-standards/SKILL.md). It owns version formatting and the upgrade, purge and verification workflow.

Baselines for all code: Rust stable 1.100.1+, `edition = "2024"`, `rust-version = "1.100"` (the `esp` Xtensa toolchain tops out at 1.100.0); Python 3.12+; Node.js >= 24 if Node is ever added. Project version is `1.0.0`; change it only when the maintainer asks. Use modern APIs directly, with no legacy shims or polyfills. Never hardcode internal `target/` subdirectories.

## Agent instructions and skills

This file is the single source of shared agent instructions; `CLAUDE.md` only imports it for Claude Code. Each portable skill (Agent Skills format) has one implementation in `.agents/skills/<name>/`, where Codex discovers it. Claude Code discovers it through the relative directory symlink `.claude/skills/<name>` → `../../.agents/skills/<name>`. Edit only the canonical copy, and add the link when you add a skill.

## Maintenance

Every text of the tray menu and the About window is a `Message` in `relay/src/i18n.rs` with a complete sentence in each of the six `relay/locales/*.json`; tests compare the catalogs. Logs, command line output and protocol errors stay English. Form of address: German "du", Turkish "sen", Spanish "tú" (Spain), French "vous". The chosen language is `FLIPPER_MCP_LANGUAGE` in the relay settings; never save a detected one.

The product name is `Flipper MCP` and the identifier is `com.devsolux.flipper` (relay `APP_ID`, tray ID, macOS bundle ID and codesign identifier, launchd label prefix); the project icon is `assets/flipper.png`. `assets/app-icon.png` (Mac app) and `assets/menu-bar.png` (macOS menu bar, one color) are drawn from it. `scripts/check_project.py` keeps these consistent. Every release needs a section `## [X.Y.Z] - YYYY-MM-DD` in `CHANGELOG.md`: `scripts/release/notes.sh` turns it into the release notes, and the release fails without it. `relay/build.rs` puts the section of the current version, and nothing else of the file, into the Mac program. The About window shows it from there and never uses Git, GitHub or a network; without a section it says that there are no notes. Version truth is `[workspace.package].version` in `Cargo.toml`; `scripts/release/version.py set X.Y.Z` writes it and every copy, including the FAP manifest and the wire handshake, which must match the source release. FAP binaries encode only major/minor version fields, so keep the complete source version in metadata and the wire handshake. Update `config/capabilities.json` and the Markdown coverage matrix together. Keep `Cargo.lock` and ESP managed-component lock files once generated and reviewed; do not fabricate them.

No publishing, cloud deployment, remote installation, flashing, production writes, commits, tags or pushes are authorized by a code change. The release workflow publishes only because the owner asked for a release and its tag was pushed. Build scripts must not imply consent to flash. Preserve user changes and make the smallest coherent change.
