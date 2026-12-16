#!/bin/sh
# NAME CODE [SCREENSHOT.png]. Requires an existing native build.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
exec python3 "$root/host/build.py" bridge "$@"
