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
# Python 3.12+ (pyproject.toml requires-python); PYTHON overrides discovery.
if [[ -z "${PYTHON:-}" ]]; then
  for candidate in python3 python3.15 python3.14 python3.13 python3.12; do
    if command -v "$candidate" >/dev/null && "$candidate" -c 'import sys; sys.exit(sys.version_info < (3, 12))'; then
      PYTHON="$candidate"; break
    fi
  done
fi
[[ -n "${PYTHON:-}" ]] || { echo 'FAIL: Python 3.12+ is required (or set PYTHON).' >&2; exit 1; }
"$PYTHON" scripts/check_project.py
for script in scripts/*.sh scripts/release/*.sh; do bash -n "$script"; done
TEMP_DIR="$(mktemp -d)"
trap 'rm -rf -- "$TEMP_DIR"' EXIT
"${CC:-cc}" -std=c11 -Wall -Wextra -Werror -pedantic   -fsanitize=address,undefined -fno-omit-frame-pointer -g   tests/test_wire_codec.c -o "$TEMP_DIR/test_wire_codec"
"$TEMP_DIR/test_wire_codec"
if [[ "$MODE" == all ]]; then
  command -v cargo >/dev/null || { echo 'FAIL: Rust tests were NOT run; Cargo is missing. --static runs only structural/C checks.' >&2; exit 1; }
  cargo +stable test --workspace
  cargo +stable clippy --workspace --all-targets -- -D warnings
  # The optional desktop tray (relay feature `tray`). Without a desktop session, the test of the
  # About window says NOT RUN.
  cargo +stable test --package flipper-mcp-relay --features tray
  cargo +stable clippy --package flipper-mcp-relay --all-targets --features tray -- -D warnings
else
  echo 'NOTE: --static excludes all Rust, ESP-IDF, FAP SDK, and hardware builds/tests.'
fi
