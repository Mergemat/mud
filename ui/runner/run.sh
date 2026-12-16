#!/bin/bash
# Keep stdout for the JSON report. Paths supplied by callers stay relative to their cwd.
set -euo pipefail
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
cache="${WAVE_TOOLS_DIR:-$here/../../.tools}/runner"
mkdir -p "$cache"
# Swift's .pcm files encode the absolute module-cache path. Staged SDKs
# reach this cache through a fresh symlink on every run.
cache=$(CDPATH='' cd -- "$cache" && pwd -P)
# Staged SDK sources have fixed timestamps. Key the helper by contents so
# installed and development copies cannot accidentally reuse stale behavior.
digest=$(shasum -a 256 < "$here/main.swift")
binary="$cache/wave-ui-runner-$(uname -m)-${digest:0:20}"
if [[ ! -x "$binary" ]]; then
    # Concurrent first invocations must never observe a partially linked binary.
    build=$(mktemp -d "$cache/build.XXXXXXXX")
    trap 'rm -rf "$build"' EXIT
    xcrun swiftc -parse-as-library -target "$(uname -m)-apple-macos12.0" -module-cache-path "$cache/modules-v2" \
        "$here/main.swift" -o "$build/wave-ui-runner" >&2
    mv -f "$build/wave-ui-runner" "$binary"
    rmdir "$build"
    trap - EXIT
fi
exec "$binary" "$here/page.js" "$@"
