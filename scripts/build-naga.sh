#!/bin/sh
# Developer and SDK builds only. The installed CLI uses its sibling binary.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
target=${CARGO_TARGET_DIR:-"$root/target/mud-naga"}
cargo build --locked --release --manifest-path "$root/tools/mud-naga/Cargo.toml" --target-dir "$target"
mkdir -p "$root/build"
name=mud-naga
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) name=mud-naga.exe ;; esac
tmp="$root/build/$name.$$"
trap 'rm -f "$tmp"' EXIT
cp "$target/release/$name" "$tmp"
mv -f "$tmp" "$root/build/$name"
