#!/usr/bin/env bash
set -euo pipefail
[[ $# -eq 2 && $1 == --port && -n $2 ]] || { echo "Usage: $0 --port SERIAL_PORT" >&2; exit 2; }
command -v espflash >/dev/null || { echo 'espflash is required.' >&2; exit 1; }
exec espflash monitor --port "$2"
