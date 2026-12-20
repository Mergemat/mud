#!/bin/bash
# Compile each isolated macOS helper once. Keep stdout free for its JSON report.
set -euo pipefail
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
case "$1" in
    runner) source="$root/ui/runner/main.mm"
        frameworks=(AppKit WebKit JavaScriptCore) ;;
    movie) source="$root/host/Movie.mm"
        frameworks=(Foundation AVFoundation CoreMedia CoreVideo CoreGraphics ImageIO) ;;
    *) exit 2 ;;
esac
flags=()
for framework in "${frameworks[@]}"; do flags+=(-framework "$framework"); done
cache="${MUD_TOOLS_DIR:-$root/.tools}/$1"
mkdir -p "$cache"
digest=$(cat "$0" "$source" | shasum -a 256)
binary="$cache/mud-$1-$(uname -m)-${digest:0:20}"
shift
if [[ ! -x "$binary" ]]; then
    build=$(mktemp -d "$cache/build.XXXXXXXX")
    trap 'rm -rf "$build"' EXIT
    xcrun clang++ -std=c++17 -fobjc-arc -mmacosx-version-min=12.0 -O2 \
        "$source" "${flags[@]}" -o "$build/helper" >&2
    mv -f "$build/helper" "$binary"
    rmdir "$build"
    trap - EXIT
fi
exec "$binary" "$@"
