#!/bin/sh
# MUD CLI launcher — builds build/mud on demand.
set -eu
MUD_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
export MUD_ROOT
if [ -d "$MUD_ROOT/build/sdk" ]; then
    export MUD_TOOLS_DIR="${MUD_TOOLS_DIR:-$MUD_ROOT/build/sdk}"
fi
export PATH="$HOME/.blood/bin:$PATH"
export BLOOD_TOOLCHAIN_AUTO=0
version=$(sh "$MUD_ROOT/scripts/blood-version.sh")
export BLOOD_BIN="${BLOOD_BIN:-$HOME/.blood/toolchains/v$version/blood}"
if [ ! -x "$BLOOD_BIN" ]; then
    echo "MUD needs Blood $version. Run blood toolchain install $version." >&2
    exit 1
fi
bin="$MUD_ROOT/build/mud"
if [ ! -x "$bin" ] || [ -n "$(find "$MUD_ROOT/pkg" "$MUD_ROOT/app" "$MUD_ROOT/workspace.blood" -type f -newer "$bin" -print -quit 2>/dev/null)" ]; then
    mkdir -p "$MUD_ROOT/build"
    (cd "$MUD_ROOT" && "$BLOOD_BIN" build mud.main --opt 3 -o "$bin" >/dev/null)
fi
if [ -z "${MUD_NAGA:-}" ]; then
    tool="$MUD_ROOT/tools/mud-naga"
    helper="$MUD_ROOT/build/mud-naga"
    if [ ! -x "$helper" ] || [ -n "$(find "$MUD_ROOT/ui/library.mudx" "$tool/src" "$tool/Cargo.toml" "$tool/Cargo.lock" -type f -newer "$helper" -print -quit)" ]; then
        "$MUD_ROOT/scripts/build-naga.sh" >&2
    fi
fi
exec "$bin" "$@"
