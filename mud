#!/bin/sh
# MUD CLI launcher — builds build/mud on demand.
set -eu
MUD_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
export MUD_ROOT
export PATH="$HOME/.blood/bin:$PATH"
bin="$MUD_ROOT/build/mud"
if [ ! -x "$bin" ] || [ -n "$(find "$MUD_ROOT/pkg" "$MUD_ROOT/app" "$MUD_ROOT/workspace.blood" -type f -newer "$bin" -print -quit 2>/dev/null)" ]; then
    mkdir -p "$MUD_ROOT/build"
    (cd "$MUD_ROOT" && blood build mud.main --opt 3 -o "$bin" >/dev/null)
fi
if [ -z "${MUD_NAGA:-}" ]; then
    tool="$MUD_ROOT/tools/mud-naga"
    helper="$MUD_ROOT/build/mud-naga"
    if [ ! -x "$helper" ] || [ -n "$(find "$MUD_ROOT/ui/library.mudx" "$tool/src" "$tool/Cargo.toml" "$tool/Cargo.lock" -type f -newer "$helper" -print -quit)" ]; then
        "$MUD_ROOT/scripts/build-naga.sh" >&2
    fi
fi
exec "$bin" "$@"
