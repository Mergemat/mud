#!/bin/sh
# Keep the project working directory and resolve the SDK beside the executable.
set -eu
launcher=$0
while [ -L "$launcher" ]; do
    target=$(readlink "$launcher")
    case "$target" in
        /*) launcher=$target ;;
        *) launcher=$(dirname "$launcher")/$target ;;
    esac
done
MUD_ROOT=$(CDPATH='' cd -- "$(dirname "$launcher")/.." && pwd -P)
export MUD_ROOT
export BLOOD_BIN="${BLOOD_BIN:-$MUD_ROOT/toolchain/blood}"
exec "$MUD_ROOT/libexec/mud" "$@"
