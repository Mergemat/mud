#!/bin/sh
# Shared by the checkout launcher, release packaging and CI.
set -eu
version=$(sed -n 's/^ *toolchain: "\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)"$/\1/p' "$(dirname "$0")/../workspace.blood")
[ -n "$version" ] || { echo 'Missing Blood version in workspace.blood' >&2; exit 1; }
printf '%s\n' "$version"
