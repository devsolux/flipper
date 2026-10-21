#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
(( $# == 0 )) || { echo "Usage: $0" >&2; exit 2; }
command -v cargo >/dev/null || { echo 'Cargo is required.' >&2; exit 1; }
cd "$ROOT"
cargo +stable build --release --package flipper-mcp-relay
