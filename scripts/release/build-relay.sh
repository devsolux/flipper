#!/usr/bin/env bash
# Locked release build of the relay for one target; prints the executable path that Cargo reports
# (no assumptions about target/ layout). FEATURES (optional, comma-separated) selects relay cargo
# features, for example `tray` for the desktop build.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 1 )) || { echo "Usage: [FEATURES=tray] $0 TARGET_TRIPLE" >&2; exit 2; }
: "${RUST_TOOLCHAIN:?Set RUST_TOOLCHAIN (for example 1.101.0)}"
# macOS bash 3.2 treats an empty array as unset under `set -u`, hence the ${features[@]+...} below.
features=()
if [[ -n "${FEATURES:-}" ]]; then
  [[ "$FEATURES" =~ ^[a-z0-9_-]+(,[a-z0-9_-]+)*$ ]] || { echo "Invalid FEATURES: $FEATURES" >&2; exit 2; }
  features=(--features "$FEATURES")
fi
# The oldest macOS the Mac programs run on, the same for both architectures.
if [[ "$1" == *-apple-darwin ]]; then export MACOSX_DEPLOYMENT_TARGET=11.0; fi
cd "$ROOT"
cargo "+$RUST_TOOLCHAIN" build --release --locked --package flipper-mcp-relay --bin flipper-mcp-relay \
  --target "$1" ${features[@]+"${features[@]}"} --message-format=json-render-diagnostics |
  python3 -c 'import json, sys
paths = [m["executable"] for m in map(json.loads, sys.stdin)
         if m.get("reason") == "compiler-artifact" and m.get("executable")
         and m["target"]["name"] == "flipper-mcp-relay"]
if len(paths) != 1:
    sys.exit(f"Expected one relay executable, found {len(paths)}")
print(paths[0])'
