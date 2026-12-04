# Working on Flipper MCP 1.0.0

Read this file, `README.md`, `docs/ARCHITECTURE.md`, `docs/PROTOCOL.md`, `docs/TOOL_COVERAGE.md`, and `VALIDATION.md` before making changes. Read the implementation and relevant tests; documentation is not proof that hardware behavior has been verified.

## Non-negotiable boundaries

- Preserve the native ESP32-S2 Rust server + Flipper companion FAP architecture. The optional relay forwards authenticated envelopes; it is not another policy engine or agent.
- The device-side fixed registry and deterministic policy authorize tool names and arguments. Never add a raw command passthrough, dynamic executable registration, LLM-based permission decision, or hidden alias.
- The companion executes native Flipper APIs using a custom, correlated UART protocol. It is not the stock Flipper CLI. UART0 is GPIO43/44 at 115200. Expansion/UART ownership and the initial PING handshake matter.
- One outstanding transaction per physical adapter. A timeout means uncertain outcome, not permission to retry. A cancelled/failed relay transaction quarantines its tunnel session.
- The server's enabled flag gates both local and relayed requests. A local stop does not preempt an already admitted physical operation.
- Keep credentials out of Debug output, logs, errors, version control, URL parameters, test fixtures, and returned tool results. Test-only tokens must be clearly dummy values.
- Local provisioning, bearer authentication, origin rejection, exact opt-in tool names, bounds and the file sandbox are mandatory. Existing security tests must not be weakened to pass.
- Each capability entry must accurately say whether it is implemented in source, default-enabled, removed, or unimplemented. Do not count Marauder CLI names as working MCP tools.
- All radio, emulation, HID, configuration and storage-mutation tools are disabled by default. Nine read-only tools are allowed by default. Per-device/target authorization is still an operator responsibility; the allowlist is not a spectrum or target-permission database.
- Marauder is a separate MCU/firmware. `protocolinfo` only reports its maintenance-protocol features, not its complete WiFi/BLE/GPS feature matrix. No generic command fallback.

## Verification commands

From the repository root:

```bash
./scripts/test.sh --static             # Python structural checks + native C sanitizers
./scripts/test.sh                      # also Rust host tests and Clippy
./scripts/build-relay.sh               # build only
./scripts/build.sh                     # configured ESP toolchain, build only
./scripts/build.sh --marauder          # optional separate-MCU adapter
make ci                                # rustfmt check + full test.sh + relay build
make security                          # gitleaks history, trivy fs, workflow linters
```

CI is local-first: GitHub Actions runs no tests or scans. Gates live in the `Makefile` and `.pre-commit-config.yaml` (install with `make hooks-install`). Do not add workflows triggered by `schedule`, `pull_request` or branch `push`; any future workflow is a tag/`workflow_dispatch` release job only, and nothing here publishes automatically.

FAP SDK builds and physical-device test gates are described in `docs/BUILD.md`. Run `cargo +stable fmt --all` when the toolchain is available, and review the diff. Do not claim a test/build was run merely because a command or CI job exists.

## Maintenance

Version truth is `[workspace.package].version` in `Cargo.toml`; the FAP manifest and wire handshake must match the source release. FAP binaries encode only major/minor version fields, so keep the complete source version in metadata and the wire handshake. Update `config/capabilities.json` and the Markdown coverage matrix together. Keep `Cargo.lock` and ESP managed-component lock files once generated and reviewed; do not fabricate them.

No automatic publishing, cloud deployment, remote installation, flashing, production writes, commits or pushes are authorized by a code change. Build scripts must not imply consent to flash. Preserve user changes and make the smallest coherent change.
