---
name: dependency-and-runtime-standards
description: Runtime baselines, dependency version formatting, and the upgrade/cleanup workflow for this repository (Rust 1.100+/edition 2024, Python 3.12+, Node 24+ if ever added). Use before adding, upgrading, or removing any dependency; before editing Cargo.toml, pyproject.toml, package.json, toolchain or runtime-version files; before changing GitHub Actions pins or runner labels in the release workflow; and when refactoring for new language or library releases.
---

# Dependency and runtime standards

These rules are permanent. They apply alongside, and never override, the
non-negotiable boundaries in the root `AGENTS.md`. The project's own version is
`1.0.0` in every manifest (`[workspace.package].version` is the source of truth); change it
only when the maintainer asks.
Use modern APIs directly: no legacy workarounds, polyfills, or compatibility shims.

## Runtime baselines

| Ecosystem | Baseline | Where it is declared |
|---|---|---|
| Rust (host) | stable **1.100.1+**, `edition = "2024"`, `resolver = "3"` | `[workspace.package]` in `Cargo.toml`: `rust-version = "1.100"` |
| Rust (ESP32-S2) | Espressif `esp` Xtensa toolchain | `firmware/rust-toolchain.toml` (`channel = "esp"`) |
| Python | **3.12+** | `pyproject.toml` `requires-python`, `.python-version` |
| Node.js | **>= 24.0.0** (no `package.json` exists today) | `"engines"`, `.nvmrc`/`.node-version` if Node is ever added |

- `rust-version` is `"1.100"`, not `"1.100.1"`: the newest `esp` toolchain release is
  1.100.0.0, and a patch-level MSRV would block firmware builds. Raise it only when the
  `esp` toolchain has a matching release.
- `firmware/rust-toolchain.toml` must stay `channel = "esp"`; Xtensa needs the Espressif fork.
- Host scripts call `cargo +stable`. Keep rustup's stable channel current (`rustup update stable`).

## Never guess versions

Get exact latest versions from the registry or the ecosystem's own tool:
`cargo search <crate> --limit 1` (or `cargo info`), `uv add --dev --bounds major <pkg>`,
`npm view <pkg> version`. A crate's or package's CHANGELOG is the source for migration
work, never memory.

## Version formatting

**Cargo.toml**: in `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`,
`[workspace.dependencies]` and `[target.'cfg(...)'.dependencies]`:
- major >= 1 → `"X"` (for example `serde = "1"`, `subtle = "2"`)
- `0.Y.Z` with `Y >= 1` → `"0.Y"` (for example `axum = "0.8"`)
- `0.0.Z` → keep `"0.0.Z"` exact (each patch is breaking)
- leave pre-releases, build metadata, operators (`^ ~ >= <= > < = *`), `workspace = true`,
  `path` and `git` untouched, except when upgrading across a breaking version
- keep inline-table keys (`features`, `optional`, `default-features`, `package`,
  `registry`) and comments
- a dependency whose comment says it is pinned (`# pinned`, `# exact`) keeps its constraint

**pyproject.toml**: compatible ranges, never `==` pins. Dev tools go in
`[dependency-groups] dev` with major bounds (`uv add --dev --bounds major`, giving
for example `"ruff>=0.17.8,<0.18.0"`). The helper scripts are stdlib-only: keep
`dependencies = []`.

**package.json** (if added): caret-prefix plain SemVer (`"^X.Y.Z"`). Leave existing range
operators, `workspace:`/`catalog:`/`file:`/`link:`/`npm:`/`git+`/URL protocols, dist-tags,
`resolutions` and `overrides` alone unless they pin outdated versions. Prefer native
Node 24 APIs (`fetch`, `fs.rm`, `fs.glob`, `--env-file`, `node:test`) over packages such as
`node-fetch`, `rimraf`, `glob` or `cross-env`.

## GitHub Actions (release workflow only)

- Use the latest release of every action, pinned to its full commit SHA with the version as a
  comment (`uses: actions/checkout@<40-hex> # v7.0.1`). Resolve a tag via
  `gh api repos/OWNER/REPO/git/ref/tags/TAG`, dereferencing annotated tags through `git/tags/SHA`.
- Prefer runner-provided tools over third-party actions (rustup, `gh`, `codesign`, `xcrun`).
  Pin tool versions too (workflow `env:` `RUST_TOOLCHAIN`, `COSIGN_RELEASE`).
- Runners have fixed names, never `-latest`: `ubuntu-24.04`, `ubuntu-24.04-arm`, `macos-26` and
  `macos-26-intel`. The structural check rejects others. If a label is ever newer than
  actionlint knows, declare it in `.github/actionlint.yaml` and remove it once actionlint does.
- Keep logic in `scripts/release/` (lintable, runnable locally); pass `${{ }}` values via `env:`
  and never interpolate them into `run:`. `sign` and `publish` are the exception: they have
  write permissions, so their steps stay in the workflow and run no code from the repository.
- Keep `permissions: contents: read` at the top. Only `sign` gets `id-token` and `attestations`,
  only `publish` gets `contents`. Use `persist-credentials: false`, `timeout-minutes` and a
  `concurrency` group.
- Only `build` uses a cache. A dry run on the default branch saves it before anything is signed;
  a run for a tag only restores it.
- When `RUST_TOOLCHAIN` changes, `RUST_MANIFEST_SHA256` changes with it: the SHA-256 of
  `https://static.rust-lang.org/dist/channel-rust-VERSION.toml`.
- Verify with `make workflow-lint` (actionlint + `zizmor --persona auditor`, online audits),
  `make test-release` and `./scripts/test.sh --static`. `scripts/outdated-actions.sh` lists
  actions and tools with a newer release.

## Cargo lints and dependency hygiene

- `[workspace.lints.cargo] unused_dependencies = "warn"`; every member has `[lints] workspace = true`.
- A dependency used only by ESP code goes under `[target.'cfg(target_os = "espidf")'.dependencies]`
  (`log`, `esp-idf-svc`). Otherwise the host build reports it as unused.
- Do not add `esp-idf-hal`/`esp-idf-sys` directly; reach them via `esp_idf_svc::hal` / `::sys`.
- ESP managed components (`[[package.metadata.esp-idf-sys.extra_components]]`) follow the
  ESP-IDF version selected in `firmware/.cargo/config.toml`, not crate versioning rules.

## Upgrade and cleanup workflow

1. **Purge first**: remove `target/`, `Cargo.lock`, `.venv/`, `__pycache__/`, tool caches
   (and `node_modules/`, Node lockfiles if Node exists) before re-resolving.
2. **Edit manifests format-preservingly** (targeted edits, `cargo add`, `uv add`); keep
   comments, key order and trailing newlines.
3. **Read changelogs** for every breaking bump (`0.Y` minor or major) in the crate source
   under `~/.cargo/registry/src/` and migrate call sites. Example from an earlier upgrade:
   axum 0.8 `Message::Text` carries `Utf8Bytes`.
4. **Edition changes**: before bumping the edition, run the old-edition code with
   `RUSTFLAGS="-W rust-2024-compatibility" cargo +stable check --workspace --all-targets`
   (in a scratch copy) and fix every report. Compiling under the new edition is not enough:
   `tail_expr_drop_order` and `if_let_rescope` change drop timing silently. The relay's
   `PendingGuard` must drop before the oneshot receiver closes, which is why `proxy` borrows
   the receiver (`&mut receive`).
5. **ESP-only code** (`cfg(target_os = "espidf")`: `main.rs`, `wifi/`, `tunnel/`,
   `config/nvs.rs`, `uart/{fap,transport}.rs`, `mcp/transport/`) cannot be compiled on the
   host. Verify every used API against the new crate source and say plainly that the ESP
   build was not run unless it was.
6. **Prefer newly stabilized std APIs** where they simplify code, after a compile probe
   confirms they are stable (1.100 has `str::trim_prefix`, `bool::toggle`, `Vec::from_fn`,
   `core::mem::DropGuard`, the `!` type and the allocator API). Example:
   `s.strip_prefix(p).unwrap_or(s)` becomes `s.trim_prefix(p)`.
7. **Never hardcode internal `target/` subdirectories** (`deps/`, `build/`, `.fingerprint/`,
   `incremental/`); their layout changed in Rust 1.100. Final artifacts in
   `target/<triple>/<profile>/` are acceptable; otherwise use `cargo metadata`
   (`target_directory`, `build_directory`) or `--message-format=json`.
8. **Regenerate locks**: `cargo generate-lockfile`, `cargo metadata --format-version 1 >/dev/null`,
   `uv lock` / `uv sync`. Commit `Cargo.lock` and `uv.lock` once reviewed; never fabricate them.
9. **Verify** the part you changed: for crates `make fmt`, `./scripts/test.sh` and
   `./scripts/build-relay.sh`; for Python tools `make py-lint`; for known vulnerabilities in a
   changed lock file `cargo audit` or `uv audit --locked --preview-features audit-command`. The
   full checks run only before a release (`AGENTS.md`). Record what ran and what could not run
   in `VALIDATION.md`.
