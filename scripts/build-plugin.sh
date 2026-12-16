#!/bin/sh
# GEN_DIR NAME CODE OUT_DIR. The host driver owns all native dependencies.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
exec python3 "$root/host/build.py" package "$@"
