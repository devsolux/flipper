#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
MODE=all
if [[ "${1:-}" == --static && $# -eq 1 ]]; then
  MODE=static
elif (( $# != 0 )); then
  echo "Usage: $0 [--static]" >&2; exit 2
fi
cd "$ROOT"
python3 scripts/check_project.py
for script in scripts/*.sh; do bash -n "$script"; done
TEMP_DIR="$(mktemp -d)"
trap 'rm -rf -- "$TEMP_DIR"' EXIT
"${CC:-cc}" -std=c11 -Wall -Wextra -Werror -pedantic   -fsanitize=address,undefined -fno-omit-frame-pointer -g   tests/test_wire_codec.c -o "$TEMP_DIR/test_wire_codec"
"$TEMP_DIR/test_wire_codec"
if [[ "$MODE" == all ]]; then
  command -v cargo >/dev/null || { echo 'FAIL: Rust tests were NOT run; Cargo is missing. --static runs only structural/C checks.' >&2; exit 1; }
  cargo +stable test --workspace --lib --tests
  cargo +stable clippy --workspace --lib --tests
else
  echo 'NOTE: --static excludes all Rust, ESP-IDF, FAP SDK, and hardware builds/tests.'
fi
