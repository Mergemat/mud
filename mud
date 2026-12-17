#!/bin/sh
# Always run from the caller's working directory, even when the toolchain is elsewhere.
set -eu
MUD_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
export MUD_ROOT
tools="$HOME/Library/Caches/mud-dev/toolchain"
if [ ! -e "$MUD_ROOT/.tools" ] && [ ! -L "$MUD_ROOT/.tools" ] && [ -d "$tools" ]; then
    ln -s "$tools" "$MUD_ROOT/.tools" 2>/dev/null || test -d "$MUD_ROOT/.tools"
fi
bin="$MUD_ROOT/target/release/mud"
if [ ! -x "$bin" ] || [ -n "$(find "$MUD_ROOT/src" "$MUD_ROOT/ui" "$MUD_ROOT/host" "$MUD_ROOT/agents" "$MUD_ROOT/editors" "$MUD_ROOT/web" "$MUD_ROOT/scripts" "$MUD_ROOT/guide" "$MUD_ROOT/examples/Filter.mud" "$MUD_ROOT/examples/Transport.html" "$MUD_ROOT/Cargo.toml" "$MUD_ROOT/Cargo.lock" -type f ! -path "*/node_modules/*" ! -name "*.pyc" ! -name ".DS_Store" -newer "$bin" -print -quit)" ]; then
    cargo build --quiet --locked --release --bin mud --manifest-path "$MUD_ROOT/Cargo.toml" --target-dir "$MUD_ROOT/target"
fi
exec "$bin" "$@"
