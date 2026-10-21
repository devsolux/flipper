#!/usr/bin/env bash
# Explicit operator action only; no build, download, erase, or auto-detected port.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
[[ $# -eq 2 && $1 == --port && -n $2 ]] || { echo "Usage: $0 --port SERIAL_PORT" >&2; exit 2; }
ELF="$ROOT/target/xtensa-esp32s2-espidf/release/flipper-mcp"
[[ -f "$ELF" ]] || { echo 'Build the matching firmware first.' >&2; exit 1; }
command -v espflash >/dev/null || { echo 'espflash is required.' >&2; exit 1; }
cd "$ROOT/firmware"
exec espflash flash --port "$2" "$ELF"
