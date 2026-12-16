#!/bin/bash
# Keep stdout for the JSON report. Paths supplied by callers stay relative to their cwd.
set -euo pipefail
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
cache="${WAVE_TOOLS_DIR:-$here/../../.tools}/runner"
binary="$cache/wave-ui-runner"
mkdir -p "$cache"
if [[ ! -x "$binary" || "$here/main.swift" -nt "$binary" || "$0" -nt "$binary" ]]; then
    # Concurrent first invocations must never observe a partially linked binary.
    build=$(mktemp -d "$cache/build.XXXXXXXX")
    trap 'rm -rf "$build"' EXIT
    xcrun swiftc -parse-as-library -target "$(uname -m)-apple-macos12.0" -module-cache-path "$cache/modules" \
        "$here/main.swift" -o "$build/wave-ui-runner" >&2
    mv -f "$build/wave-ui-runner" "$binary"
    rmdir "$build"
    trap - EXIT
fi
exec "$binary" "$here/page.js" "$@"
