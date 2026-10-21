#!/usr/bin/env bash
# Build only. This script never flashes hardware.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
FEATURES=device
if [[ "${1:-}" == --marauder && $# -eq 1 ]]; then
  FEATURES=marauder
elif (( $# != 0 )); then
  echo "Usage: $0 [--marauder]" >&2; exit 2
fi
command -v cargo >/dev/null || { echo 'Cargo/ESP toolchain is required; see docs/BUILD.md.' >&2; exit 1; }
cd "$ROOT/firmware"
cargo +esp build --release --target xtensa-esp32s2-espidf --package flipper-mcp --bin flipper-mcp --features "$FEATURES"
echo "Built ELF: $ROOT/target/xtensa-esp32s2-espidf/release/flipper-mcp"
