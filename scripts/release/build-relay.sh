#!/usr/bin/env bash
# Locked release build of the relay for one target; prints the executable path that Cargo reports
# (no assumptions about target/ layout).
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 1 )) || { echo "Usage: $0 TARGET_TRIPLE" >&2; exit 2; }
: "${RUST_TOOLCHAIN:?Set RUST_TOOLCHAIN (for example 1.100.1)}"
cd "$ROOT"
cargo "+$RUST_TOOLCHAIN" build --release --locked --package flipper-mcp-relay --bin flipper-mcp-relay \
  --target "$1" --message-format=json-render-diagnostics |
  python3 -c 'import json, sys
paths = [m["executable"] for m in map(json.loads, sys.stdin)
         if m.get("reason") == "compiler-artifact" and m.get("executable")
         and m["target"]["name"] == "flipper-mcp-relay"]
if len(paths) != 1:
    sys.exit(f"Expected one relay executable, found {len(paths)}")
print(paths[0])'
