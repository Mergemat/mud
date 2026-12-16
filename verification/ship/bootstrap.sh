#!/bin/sh
# Executed as an unprivileged user, disconnected, in a disposable container.
set -eu
umask 077
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" /tmp/source /tmp/samples
cat > /tmp/ship-nightly.tar.gz
printf '%s  /tmp/ship-nightly.tar.gz\n' "$1" | sha256sum --check -
cd /tmp/source
tar -xzf /tmp/ship-nightly.tar.gz
# Public Makefile target for the command line, compiler, server, headers and assets.
make install-core
test -x "$HOME/.local/bin/ship"
